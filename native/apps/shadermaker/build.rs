#[path = "../exe_resource.rs"]
mod exe_resource;

fn main() {
    exe_resource::embed("Flint shader preparation", &["bins"]);
}
