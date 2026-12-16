//! Embedded `oxc` TypeScript/TSX transpiler, JSX `__source` injection pass, and `oxc_resolver`
//! module resolver (zero external Node.js or bundler dependency).

use crate::error::{CompileDiagnostic, DiagnosticSeverity, RuntimeError, SourceLocation};
use oxc::allocator::Allocator;
use oxc::ast::ast::{
    Expression, IdentifierReference, ImportDeclarationSpecifier, JSXAttributeItem,
    JSXAttributeName, JSXAttributeValue, JSXElementName, JSXExpression, JSXOpeningElement,
    ModuleExportName, ObjectPropertyKind, Program, PropertyKey, Statement,
};
use oxc::ast::builder::AstBuilder;
use oxc::ast_visit::VisitMut;
use oxc::ast_visit::walk_mut::{walk_identifier_reference, walk_jsx_opening_element};
use oxc::codegen::{Codegen, CodegenOptions};
use oxc::diagnostics::OxcDiagnostic;
use oxc::parser::Parser;
use oxc::semantic::SemanticBuilder;
use oxc::span::{SPAN, SourceType};
use oxc::str::{Ident, Str};
use oxc::transformer::{ESTarget, JsxOptions, JsxRuntime, TransformOptions, Transformer};
use oxc_resolver::{ResolveOptions, Resolver};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Synthetic import source used during `oxc` automatic JSX lowering before rewriting to global factories.
const SYNTHETIC_JSX_IMPORT_SOURCE: &str = "__vmotion_internal_jsx__";
/// Suffix appended by `oxc` automatic JSX transform.
const SYNTHETIC_JSX_RUNTIME_SPEC: &str = "__vmotion_internal_jsx__/jsx-runtime";
/// Dev suffix appended if dev mode were ever toggled by a pragma.
const SYNTHETIC_JSX_DEV_RUNTIME_SPEC: &str = "__vmotion_internal_jsx__/jsx-dev-runtime";

/// Virtual SDK module specifier.
pub const VIRTUAL_SDK_SPECIFIER: &str = "@vmotion/sdk";
/// Virtual automatic JSX runtime specifier.
pub const VIRTUAL_JSX_RUNTIME_SPECIFIER: &str = "@vmotion/sdk/jsx-runtime";
/// Virtual automatic JSX dev runtime specifier.
pub const VIRTUAL_JSX_DEV_RUNTIME_SPECIFIER: &str = "@vmotion/sdk/jsx-dev-runtime";

/// Static record of a JSX element tagged during transpilation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsxSourceTag {
    /// Component or intrinsic tag name (e.g. `"Text"`, `"Scene3D"`, `"CardTexture"`).
    pub tag_name: String,
    /// Optional static string literal `id="..."` attribute if authored.
    pub id_literal: Option<String>,
    /// Exact 1-based file/line/column of the JSX opening element.
    pub location: SourceLocation,
}

/// Output of transpiling a single `.ts` / `.tsx` / `.jsx` / `.js` module to ES2022 JS.
#[derive(Debug, Clone)]
pub struct TranspileOutput {
    /// Generated ES2022 JavaScript source ready for QuickJS-NG module evaluation.
    pub code: String,
    /// Every JSX element location discovered and tagged with `__source`.
    pub jsx_tags: Vec<JsxSourceTag>,
    /// Whether the module contained any JSX opening elements.
    pub has_jsx: bool,
}

/// Resolved module target returned by [`ModuleResolver`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedModule {
    /// Built-in virtual Vmotion module (`@vmotion/sdk`, `@vmotion/sdk/jsx-runtime`).
    Virtual(String),
    /// Concrete file path on disk (`.ts`, `.tsx`, `.jsx`, `.js`, `.mjs`, `.json`, `.wgsl`, etc.).
    File(PathBuf),
}

/// Fast byte-offset to 1-based `(line, col)` index for source files.
struct LineIndex<'a> {
    source: &'a str,
    line_starts: Vec<u32>,
}

impl<'a> LineIndex<'a> {
    fn new(source: &'a str) -> Self {
        let mut line_starts = vec![0u32];
        let bytes = source.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            match bytes[i] {
                b'\n' => {
                    line_starts.push((i + 1) as u32);
                    i += 1;
                }
                b'\r' => {
                    if i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                        line_starts.push((i + 2) as u32);
                        i += 2;
                    } else {
                        line_starts.push((i + 1) as u32);
                        i += 1;
                    }
                }
                _ => i += 1,
            }
        }
        Self {
            source,
            line_starts,
        }
    }

    /// Convert a byte offset into 1-based `(line, col)` where `col` is UTF-16 units + 1.
    fn line_col(&self, offset: u32) -> (u32, u32) {
        let clamped = (offset as usize).min(self.source.len());
        let line_idx = self
            .line_starts
            .partition_point(|&start| (start as usize) <= clamped)
            .saturating_sub(1);
        let line_start = self.line_starts[line_idx] as usize;
        // Clamp to a valid char boundary to guarantee zero panics on any offset.
        let mut safe_end = clamped;
        while safe_end > line_start && !self.source.is_char_boundary(safe_end) {
            safe_end -= 1;
        }
        let col = self.source[line_start..safe_end].encode_utf16().count();
        ((line_idx + 1) as u32, (col + 1) as u32)
    }
}

/// Normalize a path string to forward slashes for cross-platform determinism in `__source.file`.
pub fn normalize_source_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// Infer `oxc::span::SourceType` from a file path (defaulting to TSX for unknown extensions).
pub fn source_type_for_path(path: &Path) -> SourceType {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("tsx") => SourceType::tsx(),
        Some("ts") | Some("mts") | Some("cts") => SourceType::ts(),
        Some("jsx") => SourceType::jsx(),
        Some("mjs") => SourceType::mjs(),
        Some("cjs") => SourceType::cjs(),
        Some("js") => SourceType::mjs(),
        _ => SourceType::tsx(),
    }
}

/// Convert `oxc` diagnostics into structured [`CompileDiagnostic`] entries with exact `file:line:col`.
fn convert_diagnostics(
    file: &str,
    line_index: &LineIndex<'_>,
    diags: &[OxcDiagnostic],
) -> Vec<CompileDiagnostic> {
    diags
        .iter()
        .map(|d| {
            let offset = d
                .labels
                .first()
                .map(|l| l.offset())
                .unwrap_or(0);
            let (line, col) = line_index.line_col(offset);
            CompileDiagnostic {
                file: file.to_owned(),
                line,
                col,
                message: d.message.to_string(),
                severity: DiagnosticSeverity::Error,
            }
        })
        .collect()
}

/// Extract a readable tag name string from a JSX element name.
fn jsx_tag_name(name: &JSXElementName<'_>) -> String {
    match name {
        JSXElementName::Identifier(id) => id.name.to_string(),
        JSXElementName::IdentifierReference(id) => id.name.to_string(),
        JSXElementName::NamespacedName(ns) => {
            format!("{}:{}", ns.namespace.name, ns.name.name)
        }
        JSXElementName::MemberExpression(me) => format_jsx_member_expr(me),
        JSXElementName::ThisExpression(_) => "this".to_owned(),
    }
}

fn format_jsx_member_expr(me: &oxc::ast::ast::JSXMemberExpression<'_>) -> String {
    use oxc::ast::ast::JSXMemberExpressionObject;
    let obj = match &me.object {
        JSXMemberExpressionObject::IdentifierReference(id) => id.name.to_string(),
        JSXMemberExpressionObject::MemberExpression(inner) => format_jsx_member_expr(inner),
        JSXMemberExpressionObject::ThisExpression(_) => "this".to_owned(),
    };
    format!("{obj}.{}", me.property.name)
}

/// Extract static string `id="..."` attribute if present on a JSX opening element.
fn extract_static_id(elem: &JSXOpeningElement<'_>) -> Option<String> {
    for item in &elem.attributes {
        if let JSXAttributeItem::Attribute(attr) = item
            && let JSXAttributeName::Identifier(ident) = &attr.name
            && ident.name == "id"
            && let Some(JSXAttributeValue::StringLiteral(lit)) = &attr.value
        {
            return lit.value.as_str().map(str::to_owned);
        }
    }
    None
}

/// Pre-transform `VisitMut` pass that injects `__source={{ file, line, col }}` on every JSX element.
struct JsxSourceTagVisitor<'a, 'b> {
    builder: AstBuilder<'a>,
    file_label: &'b str,
    line_index: &'b LineIndex<'b>,
    tags: Vec<JsxSourceTag>,
}

impl<'a, 'b> VisitMut<'a> for JsxSourceTagVisitor<'a, 'b> {
    fn visit_jsx_opening_element(&mut self, elem: &mut JSXOpeningElement<'a>) {
        // Walk nested attributes/expressions first.
        walk_jsx_opening_element(self, elem);

        if elem.span.is_unspanned() {
            return;
        }

        let (line, col) = self.line_index.line_col(elem.span.start);
        let tag_name = jsx_tag_name(&elem.name);
        let id_literal = extract_static_id(elem);
        self.tags.push(JsxSourceTag {
            tag_name,
            id_literal,
            location: SourceLocation {
                file: self.file_label.to_owned(),
                line,
                col,
            },
        });

        let already_has_source = elem.attributes.iter().any(|item| {
            matches!(
                item,
                JSXAttributeItem::Attribute(attr)
                    if matches!(&attr.name, JSXAttributeName::Identifier(id) if id.name == "__source")
            )
        });
        if already_has_source {
            return;
        }

        // Build `{ file: "<file>", line: <line>, col: <col> }`
        let file_prop = ObjectPropertyKind::new_object_property(
            SPAN,
            PropertyKey::new_static_identifier(SPAN, "file", &self.builder),
            Expression::new_string_literal(
                SPAN,
                Str::from_str_in(self.file_label, &self.builder),
                None,
                &self.builder,
            ),
            false,
            &self.builder,
        );
        let line_prop = ObjectPropertyKind::new_object_property(
            SPAN,
            PropertyKey::new_static_identifier(SPAN, "line", &self.builder),
            Expression::new_numeric_literal(SPAN, f64::from(line), None, &self.builder),
            false,
            &self.builder,
        );
        let col_prop = ObjectPropertyKind::new_object_property(
            SPAN,
            PropertyKey::new_static_identifier(SPAN, "col", &self.builder),
            Expression::new_numeric_literal(SPAN, f64::from(col), None, &self.builder),
            false,
            &self.builder,
        );

        let obj_expr = Expression::new_object_expression(
            SPAN,
            [file_prop, line_prop, col_prop],
            &self.builder,
        );
        let attr_name = JSXAttributeName::new_identifier(SPAN, "__source", &self.builder);
        let attr_val = JSXAttributeValue::new_expression_container(
            SPAN,
            JSXExpression::from(obj_expr),
            &self.builder,
        );
        let attr = JSXAttributeItem::new_attribute(SPAN, attr_name, Some(attr_val), &self.builder);
        elem.attributes.push(attr);
    }
}

/// Post-transform `VisitMut` pass that rewrites synthetic automatic-JSX runtime imports into
/// direct calls to `__vmotion_jsx`, `__vmotion_jsxs`, and `__vmotion_Fragment`.
struct RewriteVmotionJsxPass<'a> {
    allocator: &'a Allocator,
    renames: HashMap<String, &'static str>,
}

impl<'a> RewriteVmotionJsxPass<'a> {
    fn rewrite_program(&mut self, program: &mut Program<'a>) {
        // 1. Collect and strip synthetic automatic JSX runtime imports.
        let mut remove_indices = Vec::new();
        for (idx, stmt) in program.body.iter().enumerate() {
            if let Statement::ImportDeclaration(decl) = stmt {
                let src = decl.source.value.as_str();
                if src == Some(SYNTHETIC_JSX_RUNTIME_SPEC)
                    || src == Some(SYNTHETIC_JSX_DEV_RUNTIME_SPEC)
                {
                    if let Some(specifiers) = &decl.specifiers {
                        for spec in specifiers {
                            if let ImportDeclarationSpecifier::ImportSpecifier(named) = spec {
                                let imported = match &named.imported {
                                    ModuleExportName::IdentifierName(id) => id.name.as_str(),
                                    ModuleExportName::IdentifierReference(id) => id.name.as_str(),
                                    ModuleExportName::StringLiteral(lit) => {
                                        lit.value.as_str().unwrap_or("")
                                    }
                                };
                                let local = named.local.name.to_string();
                                let target = match imported {
                                    "jsx" | "jsxDEV" => Some("__vmotion_jsx"),
                                    "jsxs" => Some("__vmotion_jsxs"),
                                    "Fragment" => Some("__vmotion_Fragment"),
                                    _ => None,
                                };
                                if let Some(t) = target {
                                    self.renames.insert(local, t);
                                }
                            }
                        }
                    }
                    remove_indices.push(idx);
                }
            }
        }
        for idx in remove_indices.into_iter().rev() {
            program.body.remove(idx);
        }

        // 2. Rename generated identifier references throughout the AST.
        if !self.renames.is_empty() {
            self.visit_program(program);
        }
    }
}

impl<'a> VisitMut<'a> for RewriteVmotionJsxPass<'a> {
    fn visit_identifier_reference(&mut self, ident: &mut IdentifierReference<'a>) {
        if let Some(&replacement) = self.renames.get(ident.name.as_str()) {
            ident.name = Ident::from_str_in(replacement, &self.allocator);
        }
        walk_identifier_reference(self, ident);
    }
}

/// Transpile TypeScript / TSX / JSX / JS source code into ES2022 JS using `oxc`:
/// - Injects `__source: { file, line, col }` onto every JSX element before lowering.
/// - Lowers JSX using automatic factory calls `__vmotion_jsx`, `__vmotion_jsxs`, `__vmotion_Fragment`.
/// - Returns structured `CompileDiagnostic` errors with exact 1-based `file:line:col` on syntax errors.
pub fn transpile_source(
    source: &str,
    file_path: impl AsRef<Path>,
) -> Result<TranspileOutput, RuntimeError> {
    let path = file_path.as_ref();
    let file_label = normalize_source_path(path);
    let source_type = source_type_for_path(path);
    transpile_source_with_type(source, path, &file_label, source_type)
}

/// Transpile source text with an explicit `file_label` (e.g. project-relative path) and `SourceType`.
pub fn transpile_source_with_type(
    source: &str,
    source_path: &Path,
    file_label: &str,
    source_type: SourceType,
) -> Result<TranspileOutput, RuntimeError> {
    let allocator = Allocator::default();
    let line_index = LineIndex::new(source);

    let parsed = Parser::new(&allocator, source, source_type).parse();
    if !parsed.diagnostics.is_empty() {
        let diagnostics = convert_diagnostics(file_label, &line_index, &parsed.diagnostics);
        let diagnostics = if diagnostics.is_empty() {
            vec![CompileDiagnostic {
                file: file_label.to_owned(),
                line: 1,
                col: 1,
                message: "unrecoverable syntax error during parse".to_owned(),
                severity: DiagnosticSeverity::Error,
            }]
        } else {
            diagnostics
        };
        return Err(RuntimeError::CompileFailed {
            file: file_label.to_owned(),
            diagnostics,
        });
    }

    let mut program = parsed.program;

    // 1. Inject `__source: { file, line, col }` onto every JSX element before lowering.
    let mut source_visitor = JsxSourceTagVisitor {
        builder: AstBuilder::new(&allocator),
        file_label,
        line_index: &line_index,
        tags: Vec::new(),
    };
    if source_type.is_jsx() {
        source_visitor.visit_program(&mut program);
    }
    let jsx_tags = source_visitor.tags;
    let has_jsx = !jsx_tags.is_empty();

    // 2. Semantic analysis required by `oxc::transformer::Transformer`.
    let semantic_ret = SemanticBuilder::new().build(&program);
    if !semantic_ret.diagnostics.is_empty() {
        let diagnostics = convert_diagnostics(file_label, &line_index, &semantic_ret.diagnostics);
        return Err(RuntimeError::CompileFailed {
            file: file_label.to_owned(),
            diagnostics,
        });
    }
    let scoping = semantic_ret.semantic.into_scoping();

    // 3. Transform TypeScript + JSX -> ES2022 JS.
    let mut options = TransformOptions::from(ESTarget::ES2022);
    options.jsx = JsxOptions {
        runtime: JsxRuntime::Automatic,
        import_source: Some(SYNTHETIC_JSX_IMPORT_SOURCE.to_owned()),
        development: false,
        jsx_plugin: true,
        pure: false,
        ..JsxOptions::enable()
    };

    let transform_ret =
        Transformer::new(&allocator, source_path, &options).build_with_scoping(scoping, &mut program);
    if !transform_ret.diagnostics.is_empty() {
        let diagnostics = convert_diagnostics(file_label, &line_index, &transform_ret.diagnostics);
        return Err(RuntimeError::CompileFailed {
            file: file_label.to_owned(),
            diagnostics,
        });
    }

    // 4. Rewrite synthetic runtime imports to direct `__vmotion_jsx`/`__vmotion_jsxs`/`__vmotion_Fragment`.
    let mut rewrite_pass = RewriteVmotionJsxPass {
        allocator: &allocator,
        renames: HashMap::new(),
    };
    rewrite_pass.rewrite_program(&mut program);

    // 5. Codegen clean ES2022 JS.
    let code = Codegen::new()
        .with_options(CodegenOptions::default())
        .build(&program)
        .code;

    Ok(TranspileOutput {
        code,
        jsx_tags,
        has_jsx,
    })
}

/// Project-scoped ES module resolver backed by `oxc_resolver`.
///
/// Resolves virtual `@vmotion/sdk` specifiers, relative `.ts`/`.tsx`/`.js`/`.mjs`/`.json`/`.wgsl`
/// files, and pure-JS/TS packages inside local project `node_modules/`.
pub struct ModuleResolver {
    project_root: PathBuf,
    resolver: Resolver,
}

impl ModuleResolver {
    /// Create a resolver rooted at `project_root`.
    pub fn new(project_root: impl AsRef<Path>) -> Self {
        let root = project_root
            .as_ref()
            .canonicalize()
            .unwrap_or_else(|_| project_root.as_ref().to_path_buf());

        let options = ResolveOptions {
            extensions: vec![
                ".tsx".to_owned(),
                ".ts".to_owned(),
                ".jsx".to_owned(),
                ".js".to_owned(),
                ".mjs".to_owned(),
                ".cjs".to_owned(),
                ".json".to_owned(),
                ".wgsl".to_owned(),
            ],
            extension_alias: vec![
                (
                    ".js".to_owned(),
                    vec![".ts".to_owned(), ".tsx".to_owned(), ".js".to_owned()],
                ),
                (".mjs".to_owned(), vec![".mts".to_owned(), ".mjs".to_owned()]),
                (".jsx".to_owned(), vec![".tsx".to_owned(), ".jsx".to_owned()]),
            ],
            condition_names: vec![
                "import".to_owned(),
                "module".to_owned(),
                "browser".to_owned(),
                "default".to_owned(),
                "node".to_owned(),
            ],
            main_fields: vec!["module".to_owned(), "main".to_owned()],
            ..ResolveOptions::default()
        };

        Self {
            project_root: root,
            resolver: Resolver::new(options),
        }
    }

    /// Return the normalized project root directory.
    pub fn project_root(&self) -> &Path {
        &self.project_root
    }

    /// Resolve `specifier` imported from `from_file` (or `from_dir` when `from_file` is a directory).
    pub fn resolve(
        &self,
        from_file: &Path,
        specifier: &str,
    ) -> Result<ResolvedModule, RuntimeError> {
        if specifier == VIRTUAL_SDK_SPECIFIER
            || specifier == VIRTUAL_JSX_RUNTIME_SPECIFIER
            || specifier == VIRTUAL_JSX_DEV_RUNTIME_SPECIFIER
        {
            return Ok(ResolvedModule::Virtual(specifier.to_owned()));
        }

        let base_dir = if from_file.is_dir() {
            from_file.to_path_buf()
        } else {
            from_file
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .map(Path::to_path_buf)
                .unwrap_or_else(|| self.project_root.clone())
        };
        let abs_base = if base_dir.is_absolute() {
            base_dir
        } else {
            self.project_root.join(base_dir)
        };

        match self.resolver.resolve(&abs_base, specifier) {
            Ok(resolution) => Ok(ResolvedModule::File(resolution.into_path_buf())),
            Err(err) => Err(RuntimeError::ResolveFailed {
                specifier: specifier.to_owned(),
                from: normalize_source_path(from_file),
                reason: err.to_string(),
            }),
        }
    }

    /// Clear `oxc_resolver`'s internal filesystem cache (call on hot-reload).
    pub fn clear_cache(&self) {
        self.resolver.clear_cache();
    }
}
