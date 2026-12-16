#[tokio::main]
async fn main() -> anyhow::Result<()> {
    sgpx::run().await
}
