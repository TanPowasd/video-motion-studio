//! Build script compiling Layer 0 C++20 SIMD pixel and Bezier tessellation kernels.

fn main() {
    println!("cargo:rerun-if-changed=cpp/include/vm_native.h");
    println!("cargo:rerun-if-changed=cpp/src/vm_pixels.cpp");
    println!("cargo:rerun-if-changed=cpp/src/vm_tessellate.cpp");

    let mut build = cc::Build::new();
    build
        .cpp(true)
        .include("cpp/include")
        .file("cpp/src/vm_pixels.cpp")
        .file("cpp/src/vm_tessellate.cpp")
        .warnings(true);

    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let target_arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();

    if target_env == "msvc" {
        build
            .flag("/std:c++20")
            .flag("/O2")
            .flag("/fp:fast")
            .flag("/W4")
            .flag("/EHsc");
        if target_arch == "x86_64" {
            // Enable AVX2 + F16C intrinsics for hot SIMD loops; scalar fallback remains built-in.
            build.flag("/arch:AVX2").define("VM_ENABLE_AVX2", "1");
        }
    } else {
        build
            .flag("-std=c++20")
            .flag("-O3")
            .flag("-Wall")
            .flag("-Wextra");
        if target_arch == "x86_64" {
            build
                .flag("-mavx2")
                .flag("-mfma")
                .flag("-mf16c")
                .define("VM_ENABLE_AVX2", "1");
        }
    }

    build.compile("vmotion_native_cpp");
}
