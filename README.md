# stackvm-rs

A mini EVM interpreter in Rust, checked against revm.

Part of a set of small Rust projects for learning how web3 works from the inside. This one is "Mini EVM interpreter".

| | |
|---|---|
| Area | Execution |
| Effort | 2 weekends |
| Route | Branch, choose by interest |
| Status | In progress |

## What you build

A stack machine with about 40 opcodes: arithmetic, memory, storage, JUMP and JUMPI, and basic gas accounting. Run bytecode produced by a tiny Solidity contract and compare your results against revm.

## What you learn

Deterministic execution, why gas exists, 256-bit arithmetic, and the storage and memory model.

## Run

```sh
cargo run -- 602a60005260206000f3 1000000
cargo test
```

The first argument is hex bytecode, with or without a `0x` prefix. The optional second argument is the gas limit.

## Crates

[alloy-primitives (U256)](https://github.com/alloy-rs/core), [revm (for differential tests)](https://github.com/bluealloy/revm), hex.

## Read alongside

evm.codes, then the revm interpreter module.

## Done when

Your interpreter and revm give the same stack, storage and gas on a set of test programs.

## Notes

- Aim for about 40 opcodes. Skip precompiles, CALL and CREATE for now.

## Plan

See [PLAN.md](PLAN.md) for the milestones.
