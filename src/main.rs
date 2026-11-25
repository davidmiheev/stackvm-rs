use stackvm_rs::execute;

fn main() {
    let Some(bytecode) = std::env::args().nth(1) else {
        eprintln!("usage: stackvm-rs <hex-bytecode> [gas-limit]");
        std::process::exit(2);
    };
    let gas_limit = match std::env::args().nth(2) {
        Some(value) => match value.parse::<u64>() {
            Ok(gas_limit) => gas_limit,
            Err(error) => {
                eprintln!("invalid gas limit '{value}': {error}");
                std::process::exit(2);
            }
        },
        None => 1_000_000,
    };
    let bytecode = bytecode.strip_prefix("0x").unwrap_or(&bytecode);
    let bytecode = match hex::decode(bytecode) {
        Ok(bytecode) => bytecode,
        Err(error) => {
            eprintln!("invalid hex bytecode: {error}");
            std::process::exit(2);
        }
    };

    let result = execute(bytecode, gas_limit);
    println!("status: {:?}", result.status);
    println!("gas used: {}", result.gas_used);
    println!("gas remaining: {}", result.gas_remaining);
    println!("output: 0x{}", hex::encode(&result.output));
    println!("stack:");
    for (index, value) in result.stack.iter().enumerate() {
        println!("  {index}: {value}");
    }
    if !result.storage.is_empty() {
        println!("storage:");
        let mut storage: Vec<_> = result.storage.iter().collect();
        storage.sort_by_key(|(key, _)| **key);
        for (key, value) in storage {
            println!("  {key}: {value}");
        }
    }
}
