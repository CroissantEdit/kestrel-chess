mod attacks;
mod bench;
mod board;
mod datagen;
mod eval_hce;
mod history;
mod movegen;
mod movepick;
mod nnue;
mod search;
mod see;
mod time;
mod tt;
mod types;
mod convert;
mod uci;
mod zobrist;

fn main() {
    attacks::init();
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|a| a == "bench") {
        bench::run(args.get(2).and_then(|s| s.parse().ok()).unwrap_or(10));
    } else if args.get(1).is_some_and(|a| a == "convert") {
        convert::run(args.get(2).map(String::as_str).unwrap_or("converted.kbin"), false);
    } else if args.get(1).is_some_and(|a| a == "convertjson") {
        convert::run(args.get(2).map(String::as_str).unwrap_or("converted.kbin"), true);
    } else if args.get(1).is_some_and(|a| a == "datagen") {
        datagen::run(&args[2..].join(" "));
    } else {
        uci::run();
    }
}
