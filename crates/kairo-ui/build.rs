fn main() {
    glib_build_tools::compile_resources(
        &["resources"],
        "resources/kairo.gresource.xml",
        "kairo.gresource",
    );
}
