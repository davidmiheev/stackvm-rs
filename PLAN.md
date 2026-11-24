# Plan: Mini EVM interpreter

Area: Execution. Effort: 2 weekends (a weekend is about 12 to 16 hours). A branch: take it when the topic interests you.

## Goal

A stack machine with about 40 opcodes: arithmetic, memory, storage, JUMP and JUMPI, and basic gas accounting. Run bytecode produced by a tiny Solidity contract and compare your results against revm.

## Milestones

- [ ] Set up the machine state: program counter, stack of U256 values, memory, storage map and gas counter.
- [ ] Implement arithmetic, comparison and bitwise opcodes.
- [ ] Implement stack opcodes: PUSH, POP, DUP and SWAP.
- [ ] Implement MLOAD, MSTORE, SLOAD and SSTORE.
- [ ] Implement JUMP and JUMPI with JUMPDEST validation.
- [ ] Add gas accounting per opcode, and stop with out-of-gas when it runs out.
- [ ] Compile a tiny Solidity contract and run its bytecode.
- [ ] Differential tests: run the same programs in revm and compare stack, storage and gas.

## Done when

Your interpreter and revm give the same stack, storage and gas on a set of test programs.

## Crates

- [alloy-primitives (U256)](https://github.com/alloy-rs/core)
- [revm (for differential tests)](https://github.com/bluealloy/revm)
- hex

## Read alongside

evm.codes, then the revm interpreter module.

## Notes

- Aim for about 40 opcodes. Skip precompiles, CALL and CREATE for now.

## Log

Write down what surprised you, what broke and what you would change.
