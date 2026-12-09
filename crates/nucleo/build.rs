// Compila proto/gacetin.proto sin protoc (protox es un compilador de protobuf en Rust).
fn main() {
    let fds = protox::compile(["gacetin.proto"], ["../../proto"]).expect("proto/gacetin.proto");
    tonic_prost_build::configure().compile_fds(fds).expect("código gRPC");
    println!("cargo:rerun-if-changed=../../proto/gacetin.proto");
}
