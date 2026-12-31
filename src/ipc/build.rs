use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo::rerun-if-changed=proto");

    // `protox` compiles the files in Rust, so building doesn't require `protoc`
    let descriptors = protox::compile(
        ["wasmq/v1/storage.proto", "wasmq/v1/scheduler.proto"],
        ["proto"],
    )?;
    tonic_prost_build::compile_fds(descriptors)?;

    Ok(())
}
