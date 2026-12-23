fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::var("CARGO_CFG_TARGET_OS")? == "windows" {
        let version = env!("CARGO_PKG_VERSION");
        winresource::WindowsResource::new()
            .set("ProductName", "Lexift Next")
            .set("FileDescription", "Lexift Next Deployment Helper")
            .set("InternalName", "LexiftDeploy")
            .set("OriginalFilename", "lexift-deploy.exe")
            .set("ProductVersion", version)
            .set("FileVersion", version)
            .compile()?;
    }
    Ok(())
}
