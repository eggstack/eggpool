fn main() {
    let client = eggfetch_core::Client::builder().build();
    std::hint::black_box(&client);
    println!("probe-a");
}
