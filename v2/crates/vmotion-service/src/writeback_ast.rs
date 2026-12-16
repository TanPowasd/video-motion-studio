//! `oxc` AST JSX inspector, byte-span editor, and LCS Unified Diff generator supporting
//! [`crate::writeback`].

use crate::error::{ServiceError, ServiceResult};
use crate::journal::normalize_slash_path;
use oxc::allocator::Allocator;
use oxc::ast::ast::{
    Expression, JSXAttributeItem, JSXAttributeName, JSXAttributeValue, JSXChild, JSXElement,
    JSXExpression, JSXOpeningElement, UnaryOperator,
};
use oxc::ast_visit::Visit;
use oxc::ast_visit::walk::walk_jsx_element;
use oxc::parser::Parser;
use oxc::span::GetSpan;
use std::fmt::Write as _;
use std::path::Path;
use vmotion_runtime::source_type_for_path;

#[derive(Debug, Clone)]
pub(crate) struct ByteEdit {
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) replacement: String,
}

#[derive(Debug, Clone)]
pub(crate) struct ParsedAttrInfo {
    pub(crate) name: String,
    pub(crate) attr_start: usize,
    pub(crate) attr_end: usize,
    pub(crate) value_span: Option<(usize, usize)>,
    pub(crate) is_static: bool,
    pub(crate) old_expr: String,
    pub(crate) line: u32,
    pub(crate) col: u32,
}

#[derive(Debug, Clone)]
pub(crate) struct ParsedTextChild {
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) is_static: bool,
    pub(crate) old_expr: String,
    pub(crate) line: u32,
    pub(crate) col: u32,
}

#[derive(Debug, Clone)]
pub(crate) struct ParsedJsxNode {
    pub(crate) id_literal: Option<String>,
    pub(crate) open_line: u32,
    pub(crate) open_col: u32,
    pub(crate) insert_offset: usize,
    pub(crate) attrs: Vec<ParsedAttrInfo>,
    pub(crate) text_child: Option<ParsedTextChild>,
}

struct LineIndex<'a> {
    source: &'a str,
    starts: Vec<usize>,
}

impl<'a> LineIndex<'a> {
    fn new(source: &'a str) -> Self {
        let mut starts = vec![0usize];
        for (i, &b) in source.as_bytes().iter().enumerate() {
            if b == b'\n' {
                starts.push(i + 1);
            }
        }
        Self { source, starts }
    }

    fn line_col(&self, offset: usize) -> (u32, u32) {
        let clamped = offset.min(self.source.len());
        let idx = self
            .starts
            .partition_point(|&s| s <= clamped)
            .saturating_sub(1);
        let line_start = self.starts[idx];
        let mut end = clamped;
        while end > line_start && !self.source.is_char_boundary(end) {
            end -= 1;
        }
        let col = self.source[line_start..end].chars().count() + 1;
        ((idx + 1) as u32, col as u32)
    }
}

struct JsxCollector<'a, 's> {
    source: &'s str,
    lines: &'s LineIndex<'s>,
    nodes: Vec<ParsedJsxNode>,
    _marker: std::marker::PhantomData<&'a ()>,
}

impl<'a, 's> Visit<'a> for JsxCollector<'a, 's> {
    fn visit_jsx_element(&mut self, elem: &JSXElement<'a>) {
        let opening = &elem.opening_element;
        let open_start = opening.span.start as usize;
        let open_end = opening.span.end as usize;
        let (open_line, open_col) = self.lines.line_col(open_start);

        let insert_offset = compute_attr_insert_offset(self.source, open_end);
        let id_literal = extract_opening_static_id(opening);

        let mut attrs = Vec::new();
        for item in &opening.attributes {
            if let JSXAttributeItem::Attribute(attr) = item
                && let JSXAttributeName::Identifier(ident) = &attr.name
            {
                let a_start = attr.span.start as usize;
                let a_end = attr.span.end as usize;
                let (a_line, a_col) = self.lines.line_col(a_start);
                let (is_static, value_span, old_expr) = match &attr.value {
                    None => (true, None, "true".to_owned()),
                    Some(JSXAttributeValue::StringLiteral(lit)) => {
                        let s = lit.span.start as usize;
                        let e = lit.span.end as usize;
                        (true, Some((s, e)), slice_safe(self.source, s, e).to_owned())
                    }
                    Some(JSXAttributeValue::ExpressionContainer(ec)) => {
                        let s = ec.span.start as usize;
                        let e = ec.span.end as usize;
                        let is_lit = is_static_jsx_expression(&ec.expression);
                        let raw_expr = slice_safe(self.source, s, e).to_owned();
                        (is_lit, Some((s, e)), raw_expr)
                    }
                    Some(other) => {
                        let sp = other.span();
                        let s = sp.start as usize;
                        let e = sp.end as usize;
                        (false, Some((s, e)), slice_safe(self.source, s, e).to_owned())
                    }
                };
                attrs.push(ParsedAttrInfo {
                    name: ident.name.to_string(),
                    attr_start: a_start,
                    attr_end: a_end,
                    value_span,
                    is_static,
                    old_expr,
                    line: a_line,
                    col: a_col,
                });
            }
        }

        let text_child = inspect_single_text_child(self.source, self.lines, elem);

        self.nodes.push(ParsedJsxNode {
            id_literal,
            open_line,
            open_col,
            insert_offset,
            attrs,
            text_child,
        });

        walk_jsx_element(self, elem);
    }
}

/// Parse a TSX/JSX source string with `oxc` and collect all JSX opening elements and attributes.
pub(crate) fn parse_tsx_jsx_nodes(source: &str, path: &Path) -> ServiceResult<Vec<ParsedJsxNode>> {
    let allocator = Allocator::default();
    let source_type = source_type_for_path(path);
    let parsed = Parser::new(&allocator, source, source_type).parse();
    if !parsed.diagnostics.is_empty() {
        let msg = parsed
            .diagnostics
            .iter()
            .map(|d| d.message.to_string())
            .collect::<Vec<_>>()
            .join("; ");
        return Err(ServiceError::Writeback(format!(
            "failed to parse {} for write-back: {msg}",
            normalize_slash_path(path)
        )));
    }
    let lines = LineIndex::new(source);
    let mut visitor = JsxCollector {
        source,
        lines: &lines,
        nodes: Vec::new(),
        _marker: std::marker::PhantomData,
    };
    visitor.visit_program(&parsed.program);
    Ok(visitor.nodes)
}

/// Apply a set of non-overlapping byte-span edits to `source` in descending offset order.
pub(crate) fn apply_byte_edits(source: &str, mut edits: Vec<ByteEdit>) -> ServiceResult<String> {
    edits.sort_by(|a, b| b.start.cmp(&a.start).then_with(|| b.end.cmp(&a.end)));

    let mut out = source.to_owned();
    let mut last_start = usize::MAX;
    for edit in edits {
        if edit.end > edit.start && edit.end > last_start {
            return Err(ServiceError::Writeback(
                "overlapping AST byte spans encountered during write-back".into(),
            ));
        }
        if edit.start > out.len()
            || edit.end > out.len()
            || !out.is_char_boundary(edit.start)
            || !out.is_char_boundary(edit.end)
        {
            return Err(ServiceError::Writeback(
                "AST byte span out of valid UTF-8 boundaries".into(),
            ));
        }
        out.replace_range(edit.start..edit.end, &edit.replacement);
        last_start = edit.start;
    }
    Ok(out)
}

fn inspect_single_text_child(
    source: &str,
    lines: &LineIndex<'_>,
    elem: &JSXElement<'_>,
) -> Option<ParsedTextChild> {
    let meaningful: Vec<&JSXChild<'_>> = elem
        .children
        .iter()
        .filter(|ch| match ch {
            JSXChild::Text(t) => !t.value.trim().is_empty(),
            _ => true,
        })
        .collect();
    if meaningful.len() != 1 {
        return None;
    }
    match meaningful[0] {
        JSXChild::Text(t) => {
            let s = t.span.start as usize;
            let e = t.span.end as usize;
            let (line, col) = lines.line_col(s);
            Some(ParsedTextChild {
                start: s,
                end: e,
                is_static: true,
                old_expr: slice_safe(source, s, e).trim().to_owned(),
                line,
                col,
            })
        }
        JSXChild::ExpressionContainer(ec) => {
            let s = ec.span.start as usize;
            let e = ec.span.end as usize;
            let (line, col) = lines.line_col(s);
            Some(ParsedTextChild {
                start: s,
                end: e,
                is_static: is_static_jsx_expression(&ec.expression),
                old_expr: slice_safe(source, s, e).to_owned(),
                line,
                col,
            })
        }
        _ => None,
    }
}

fn compute_attr_insert_offset(source: &str, open_end: usize) -> usize {
    let end = open_end.min(source.len());
    if end >= 2 && source.as_bytes().get(end - 2..end) == Some(b"/>") {
        end - 2
    } else if end >= 1 && source.as_bytes().get(end - 1) == Some(&b'>') {
        end - 1
    } else {
        end
    }
}

fn extract_opening_static_id(opening: &JSXOpeningElement<'_>) -> Option<String> {
    for item in &opening.attributes {
        if let JSXAttributeItem::Attribute(attr) = item
            && let JSXAttributeName::Identifier(ident) = &attr.name
            && ident.name == "id"
        {
            match &attr.value {
                Some(JSXAttributeValue::StringLiteral(lit)) => {
                    return lit.value.as_str().map(str::to_owned);
                }
                Some(JSXAttributeValue::ExpressionContainer(ec)) => {
                    if let JSXExpression::StringLiteral(lit) = &ec.expression {
                        return lit.value.as_str().map(str::to_owned);
                    }
                }
                _ => {}
            }
        }
    }
    None
}

fn is_static_jsx_expression(expr: &JSXExpression<'_>) -> bool {
    match expr.as_expression() {
        Some(inner) => is_static_expression(inner),
        None => false,
    }
}

fn is_static_expression(expr: &Expression<'_>) -> bool {
    match expr {
        Expression::NumericLiteral(_)
        | Expression::StringLiteral(_)
        | Expression::BooleanLiteral(_)
        | Expression::NullLiteral(_) => true,
        Expression::UnaryExpression(unary) => {
            matches!(
                unary.operator,
                UnaryOperator::UnaryNegation | UnaryOperator::UnaryPlus
            ) && matches!(unary.argument, Expression::NumericLiteral(_))
        }
        Expression::TemplateLiteral(tpl) => tpl.expressions.is_empty(),
        Expression::ParenthesizedExpression(p) => is_static_expression(&p.expression),
        _ => false,
    }
}

fn slice_safe(source: &str, start: usize, end: usize) -> &str {
    let s = start.min(source.len());
    let e = end.min(source.len()).max(s);
    if source.is_char_boundary(s) && source.is_char_boundary(e) {
        &source[s..e]
    } else {
        ""
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiffOp<'a> {
    Equal(&'a str),
    Delete(&'a str),
    Insert(&'a str),
}

/// Generate a standard Unified Diff (`--- a/<path>\n+++ b/<path>\n@@ ... @@`) between two texts.
pub fn generate_unified_diff(file_label: &str, old_text: &str, new_text: &str) -> String {
    let old_lines: Vec<&str> = old_text.lines().collect();
    let new_lines: Vec<&str> = new_text.lines().collect();
    let ops = compute_line_diff(&old_lines, &new_lines);

    if ops.iter().all(|op| matches!(op, DiffOp::Equal(_))) {
        return String::new();
    }

    let context: usize = 3;
    let changed_indices: Vec<usize> = ops
        .iter()
        .enumerate()
        .filter_map(|(i, op)| (!matches!(op, DiffOp::Equal(_))).then_some(i))
        .collect();

    let mut hunk_ranges: Vec<(usize, usize)> = Vec::new();
    for idx in changed_indices {
        let start = idx.saturating_sub(context);
        let end = (idx + context + 1).min(ops.len());
        if let Some(last) = hunk_ranges.last_mut()
            && start <= last.1
        {
            last.1 = last.1.max(end);
            continue;
        }
        hunk_ranges.push((start, end));
    }

    let mut out = String::new();
    let _ = writeln!(out, "--- a/{file_label}");
    let _ = writeln!(out, "+++ b/{file_label}");

    for (h_start, h_end) in hunk_ranges {
        let mut old_before = 0usize;
        let mut new_before = 0usize;
        for op in &ops[..h_start] {
            match op {
                DiffOp::Equal(_) => {
                    old_before += 1;
                    new_before += 1;
                }
                DiffOp::Delete(_) => old_before += 1,
                DiffOp::Insert(_) => new_before += 1,
            }
        }
        let mut old_count = 0usize;
        let mut new_count = 0usize;
        for op in &ops[h_start..h_end] {
            match op {
                DiffOp::Equal(_) => {
                    old_count += 1;
                    new_count += 1;
                }
                DiffOp::Delete(_) => old_count += 1,
                DiffOp::Insert(_) => new_count += 1,
            }
        }
        let old_start = if old_count == 0 {
            old_before
        } else {
            old_before + 1
        };
        let new_start = if new_count == 0 {
            new_before
        } else {
            new_before + 1
        };
        let _ = writeln!(
            out,
            "@@ -{old_start},{old_count} +{new_start},{new_count} @@"
        );
        for op in &ops[h_start..h_end] {
            match op {
                DiffOp::Equal(line) => {
                    let _ = writeln!(out, " {line}");
                }
                DiffOp::Delete(line) => {
                    let _ = writeln!(out, "-{line}");
                }
                DiffOp::Insert(line) => {
                    let _ = writeln!(out, "+{line}");
                }
            }
        }
    }
    out
}

fn compute_line_diff<'a>(old: &[&'a str], new: &[&'a str]) -> Vec<DiffOp<'a>> {
    let mut prefix = 0usize;
    while prefix < old.len() && prefix < new.len() && old[prefix] == new[prefix] {
        prefix += 1;
    }
    let mut suffix = 0usize;
    while suffix < (old.len() - prefix)
        && suffix < (new.len() - prefix)
        && old[old.len() - 1 - suffix] == new[new.len() - 1 - suffix]
    {
        suffix += 1;
    }

    let mid_old = &old[prefix..old.len() - suffix];
    let mid_new = &new[prefix..new.len() - suffix];

    let mut ops = Vec::with_capacity(old.len() + new.len());
    for &line in &old[..prefix] {
        ops.push(DiffOp::Equal(line));
    }

    let m = mid_old.len();
    let n = mid_new.len();
    if m.saturating_mul(n) > 4_000_000 {
        for &l in mid_old {
            ops.push(DiffOp::Delete(l));
        }
        for &l in mid_new {
            ops.push(DiffOp::Insert(l));
        }
    } else {
        let mut dp = vec![vec![0u32; n + 1]; m + 1];
        for i in (0..m).rev() {
            for j in (0..n).rev() {
                dp[i][j] = if mid_old[i] == mid_new[j] {
                    dp[i + 1][j + 1] + 1
                } else {
                    dp[i + 1][j].max(dp[i][j + 1])
                };
            }
        }
        let mut i = 0usize;
        let mut j = 0usize;
        while i < m && j < n {
            if mid_old[i] == mid_new[j] {
                ops.push(DiffOp::Equal(mid_old[i]));
                i += 1;
                j += 1;
            } else if dp[i + 1][j] >= dp[i][j + 1] {
                ops.push(DiffOp::Delete(mid_old[i]));
                i += 1;
            } else {
                ops.push(DiffOp::Insert(mid_new[j]));
                j += 1;
            }
        }
        while i < m {
            ops.push(DiffOp::Delete(mid_old[i]));
            i += 1;
        }
        while j < n {
            ops.push(DiffOp::Insert(mid_new[j]));
            j += 1;
        }
    }

    for &line in &old[old.len() - suffix..] {
        ops.push(DiffOp::Equal(line));
    }
    ops
}
