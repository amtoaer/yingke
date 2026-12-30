mod bytevc2;
mod dist;

fn main() -> std::io::Result<()> {
    bytevc2::build()
}
