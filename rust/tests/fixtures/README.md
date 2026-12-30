# Shared Rust test inputs

[framework.rs](framework.rs) builds a small synthetic Android framework in
a caller-owned test directory. ART, session and daemon tests use it to
exercise SDK selection and launch preparation without checking generated
DEX or APK files into the repository. The shared job-definition vector
lives in [tests/fixtures](../../../tests/fixtures).
