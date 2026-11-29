use revm::context::{CfgEnv, Context as RevmContext, TxEnv};
use revm::context_interface::result::{ExecutionResult, SuccessReason};
use revm::database::{BenchmarkDB, BENCH_CALLER, BENCH_TARGET};
use revm::interpreter::interpreter_types::{InterpreterTypes, MemoryTr, StackTr};
use revm::interpreter::Interpreter;
use revm::primitives::{hardfork::SpecId, Bytes, TxKind, U256};
use revm::state::{Bytecode, EvmState};
use revm::{InspectEvm, Inspector, MainBuilder, MainContext};
use stackvm_rs::{Context as VmContext, Machine, Status};
use std::collections::HashMap;

#[derive(Default, Debug)]
struct Capture {
    stack: Vec<U256>,
    memory: Vec<u8>,
    gas_remaining: u64,
}

impl<CTX, INTR> Inspector<CTX, INTR> for Capture
where
    INTR: InterpreterTypes,
    INTR::Stack: StackTr,
    INTR::Memory: MemoryTr,
{
    fn step_end(&mut self, interp: &mut Interpreter<INTR>, _context: &mut CTX) {
        self.stack = interp.stack.data().to_vec();
        let memory_len = interp.memory.size();
        self.memory = interp.memory.slice(0..memory_len).to_vec();
        self.gas_remaining = interp.gas.remaining();
    }
}

fn intrinsic_gas(calldata: &[u8]) -> u64 {
    21_000
        + calldata
            .iter()
            .map(|byte| if *byte == 0 { 4 } else { 16 })
            .sum::<u64>()
}

fn run_revm(code: &[u8], frame_gas: u64, calldata: &[u8]) -> (ExecutionResult, EvmState, Capture) {
    let bytecode = Bytecode::new_raw(Bytes::copy_from_slice(code));
    let db = BenchmarkDB::new_bytecode(bytecode);
    let ctx = RevmContext::mainnet()
        .with_db(db)
        .with_cfg(CfgEnv::new_with_spec(SpecId::CANCUN));
    let mut evm = ctx.build_mainnet_with_inspector(Capture::default());

    let output = evm
        .inspect_tx(
            TxEnv::builder()
                .caller(BENCH_CALLER)
                .kind(TxKind::Call(BENCH_TARGET))
                .gas_limit(frame_gas + intrinsic_gas(calldata))
                .data(Bytes::copy_from_slice(calldata))
                .build()
                .unwrap(),
        )
        .unwrap();
    let capture = std::mem::take(&mut evm.inspector);
    (output.result, output.state, capture)
}

fn assert_same_execution(bytecode: &str, frame_gas: u64) {
    assert_same_execution_with_calldata(bytecode, frame_gas, &[]);
}

fn assert_same_execution_with_calldata(bytecode: &str, frame_gas: u64, calldata: &[u8]) {
    let code = hex::decode(bytecode).unwrap();
    let context = VmContext {
        calldata: calldata.to_vec(),
        ..VmContext::default()
    };
    let ours = Machine::with_context(code.clone(), frame_gas, context).run();
    let (revm_result, revm_state, capture) = run_revm(&code, frame_gas, calldata);

    assert!(
        revm_result.is_success(),
        "revm execution failed: {revm_result:?}"
    );
    let expected_status = match &revm_result {
        ExecutionResult::Success { reason, .. } => match reason {
            SuccessReason::Stop => Status::Stopped,
            SuccessReason::Return => Status::Returned,
            SuccessReason::SelfDestruct => {
                panic!("selfdestruct is outside the supported opcode subset")
            }
        },
        result => panic!("revm execution failed: {result:?}"),
    };
    assert_eq!(ours.status, expected_status, "termination status mismatch");
    assert_eq!(ours.stack, capture.stack, "stack mismatch");
    assert_eq!(ours.memory, capture.memory, "memory mismatch");
    assert_eq!(
        ours.gas_remaining, capture.gas_remaining,
        "frame gas mismatch"
    );
    assert_eq!(
        ours.output,
        revm_result
            .output()
            .map_or_else(Vec::new, |output| output.to_vec()),
        "output mismatch"
    );

    let revm_storage: HashMap<U256, U256> = revm_state
        .get(&BENCH_TARGET)
        .map(|account| {
            account
                .storage
                .iter()
                .map(|(key, value)| (*key, value.present_value()))
                .filter(|(_, value)| !value.is_zero())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(ours.storage, revm_storage, "storage mismatch");
}

#[test]
fn arithmetic_matches_revm() {
    // 3 - 2, finishing with one word on the stack.
    assert_same_execution("600260030300", 1_000);
}

#[test]
fn memory_and_return_match_revm() {
    // Store 42, reload it, and return the 32 bytes at memory offset zero.
    assert_same_execution("602a60005260005160206000f3", 1_000);
}

#[test]
fn storage_matches_revm() {
    // Store 42 at slot zero, reload it, and stop.
    assert_same_execution("602a60005560005400", 30_000);
}

#[test]
fn jump_matches_revm() {
    // Jump over STOP to a real JUMPDEST and push 42.
    assert_same_execution("600456005b602a00", 1_000);
}

#[test]
fn arithmetic_bitwise_and_hashing_programs_match_revm() {
    for (bytecode, gas) in [
        ("6005600760050800", 1_000),       // ADDMOD: (5 + 7) % 5
        ("6006600760050900", 1_000),       // MULMOD: (5 * 7) % 6
        ("600560020a00", 1_000),           // EXP: 2^5
        ("60ff60000b00", 1_000),           // SIGNEXTEND byte zero of 0xff
        ("600160041b00", 1_000),           // SHL: 1 << 4
        ("601060041c00", 1_000),           // SHR: 16 >> 4
        ("600360021000", 1_000),           // LT: 2 < 3
        ("611234601f1a00", 1_000),         // BYTE: low byte of 0x1234
        ("602a600052602060002000", 2_000), // SHA3 over memory containing 42
    ] {
        assert_same_execution(bytecode, gas);
    }
}

#[test]
fn repeated_storage_write_matches_revm() {
    assert_same_execution("6001600055600260005500", 30_000);
}

#[test]
fn tiny_solidity_contract_matches_revm() {
    // Tiny.add(5): function selector plus one ABI-encoded uint256 argument.
    let calldata =
        hex::decode("1003e2d20000000000000000000000000000000000000000000000000000000000000005")
            .unwrap();
    assert_same_execution_with_calldata(
        include_str!("fixtures/Tiny.bin-runtime"),
        100_000,
        &calldata,
    );
}
