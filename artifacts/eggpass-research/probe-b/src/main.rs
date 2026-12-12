fn main() {
    let client = eggfetch_core::Client::builder().build();
    std::hint::black_box(&client);
    let oauth = eggpass_auth::OAuthClient::new(
        eggpass_auth::EggfetchClient::builder().build(),
        eggpass_auth::OAuthProviderConfig::xai(),
    );
    let pending = oauth
        .begin_authorization("http://127.0.0.1:43123/callback", None)
        .ok();
    std::hint::black_box(&pending);
    println!("probe-b");
}
