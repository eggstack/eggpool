fn main() { let u = url::Url::parse("https://auth.x.ai/oauth2/token").unwrap(); println!("{}", u.host_str().unwrap()); }
