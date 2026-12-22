use pg_engine::rng::{Alea, SeedRandom, js_shuffle};
use pg_engine::static_data::static_data;

fn main() {
    let sd = static_data();
    assert_eq!(sd.maps.len(), 31);
    assert_eq!(sd.decks.standard.len(), 43);

    let seeds = [
        "test-seed-1",
        "42",
        "",
        "public-replay",
        "6b0b367cd71e6034fc529f95",
        "hello-world-üñîçødé",
        "0.12345678901234567",
    ];
    let items: Vec<usize> = (0..43).collect();

    let mut out = serde_json::Map::new();
    for seed in seeds {
        let mut sr = SeedRandom::new(seed);
        let floats: Vec<f64> = (0..20).map(|_| sr.next_f64()).collect();
        let strings: Vec<String> = (0..20).map(|_| sr.next_seed_string()).collect();

        let mut alea = Alea::new(seed);
        let ints: Vec<i32> = (0..20).map(|_| alea.int32()).collect();

        let shuffled = js_shuffle(&items, seed);
        let mut sr2 = SeedRandom::new(seed);
        let chained_seed = sr2.next_seed_string();
        let shuffled2 = js_shuffle(&items, &chained_seed);

        out.insert(
            seed.to_string(),
            serde_json::json!({
                "floats": floats,
                "strings": strings,
                "ints": ints,
                "shuffled": shuffled,
                "shuffled2": shuffled2,
            }),
        );
    }
    println!("{}", serde_json::to_string(&out).unwrap());
}
