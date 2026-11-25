use alloy_primitives::{keccak256, U256, U512};
use std::collections::{HashMap, HashSet};

const STACK_LIMIT: usize = 1024;

const GAS_BASE: u64 = 2;
const GAS_VERY_LOW: u64 = 3;
const GAS_LOW: u64 = 5;
const GAS_MID: u64 = 8;
const GAS_HIGH: u64 = 10;
const GAS_JUMP_DEST: u64 = 1;
const GAS_SHA3: u64 = 30;
const GAS_SHA3_WORD: u64 = 6;
const GAS_COPY_WORD: u64 = 3;
const GAS_SLOAD_COLD: u64 = 2100;
const GAS_SLOAD_WARM: u64 = 100;
const GAS_SSTORE_COLD: u64 = 2100;
const GAS_SSTORE_STATIC: u64 = 100;
const GAS_SSTORE_SET_WITHOUT_LOAD: u64 = 19_900;
const GAS_SSTORE_RESET_WITHOUT_COLD: u64 = 4_900;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Context {
    pub address: U256,
    pub caller: U256,
    pub origin: U256,
    pub call_value: U256,
    pub calldata: Vec<u8>,
    pub gas_price: U256,
    pub block_number: U256,
    pub timestamp: U256,
    pub coinbase: U256,
    pub prevrandao: U256,
    pub gas_limit: U256,
    pub base_fee: U256,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Running,
    Stopped,
    Returned,
    Reverted,
    ReturnDataOutOfBounds,
    OutOfGas,
    InvalidOpcode(u8),
    UnsupportedOpcode(u8),
    InvalidJump,
    StackUnderflow,
    StackOverflow,
}

impl Status {
    pub fn is_running(self) -> bool {
        matches!(self, Self::Running)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutionResult {
    pub status: Status,
    pub gas_used: u64,
    pub gas_remaining: u64,
    pub stack: Vec<U256>,
    pub memory: Vec<u8>,
    pub storage: HashMap<U256, U256>,
    pub output: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct Machine {
    code: Vec<u8>,
    pc: usize,
    stack: Vec<U256>,
    memory: Vec<u8>,
    storage: HashMap<U256, U256>,
    original_storage: HashMap<U256, U256>,
    accessed_storage: HashSet<U256>,
    jumpdests: HashSet<usize>,
    gas_limit: u64,
    gas_remaining: u64,
    status: Status,
    output: Vec<u8>,
    context: Context,
}

impl Machine {
    pub fn new(code: Vec<u8>, gas_limit: u64) -> Self {
        Self::with_context(code, gas_limit, Context::default())
    }

    pub fn with_context(code: Vec<u8>, gas_limit: u64, context: Context) -> Self {
        let jumpdests = find_jumpdests(&code);
        Self {
            code,
            pc: 0,
            stack: Vec::new(),
            memory: Vec::new(),
            storage: HashMap::new(),
            original_storage: HashMap::new(),
            accessed_storage: HashSet::new(),
            jumpdests,
            gas_limit,
            gas_remaining: gas_limit,
            status: Status::Running,
            output: Vec::new(),
            context,
        }
    }

    pub fn status(&self) -> Status {
        self.status
    }

    pub fn pc(&self) -> usize {
        self.pc
    }

    pub fn stack(&self) -> &[U256] {
        &self.stack
    }

    pub fn memory(&self) -> &[u8] {
        &self.memory
    }

    pub fn storage(&self) -> &HashMap<U256, U256> {
        &self.storage
    }

    pub fn gas_remaining(&self) -> u64 {
        self.gas_remaining
    }

    pub fn run(&mut self) -> ExecutionResult {
        while self.status.is_running() {
            self.step();
        }
        self.result()
    }

    pub fn result(&self) -> ExecutionResult {
        ExecutionResult {
            status: self.status,
            gas_used: self.gas_limit.saturating_sub(self.gas_remaining),
            gas_remaining: self.gas_remaining,
            stack: self.stack.clone(),
            memory: self.memory.clone(),
            storage: self.storage.clone(),
            output: self.output.clone(),
        }
    }

    pub fn step(&mut self) {
        if !self.status.is_running() {
            return;
        }

        if let Err(status) = self.execute_step() {
            self.rollback_storage();
            self.gas_remaining = 0;
            self.status = status;
        }
    }

    fn execute_step(&mut self) -> Result<(), Status> {
        if self.pc >= self.code.len() {
            self.status = Status::Stopped;
            return Ok(());
        }

        let opcode_pc = self.pc;
        let op = self.code[self.pc];
        self.pc += 1;

        match op {
            0x00 => {
                self.charge(0)?;
                self.status = Status::Stopped;
            }
            0x01 => {
                self.charge(GAS_VERY_LOW)?;
                let a = self.pop()?;
                let b = self.pop()?;
                self.push(b.wrapping_add(a))?;
            }
            0x02 => {
                self.charge(GAS_LOW)?;
                let a = self.pop()?;
                let b = self.pop()?;
                self.push(b.wrapping_mul(a))?;
            }
            0x03 => {
                self.charge(GAS_VERY_LOW)?;
                let a = self.pop()?;
                let b = self.pop()?;
                self.push(a.wrapping_sub(b))?;
            }
            0x04 => {
                self.charge(GAS_LOW)?;
                let dividend = self.pop()?;
                let divisor = self.pop()?;
                let value = if divisor.is_zero() {
                    U256::ZERO
                } else {
                    dividend.wrapping_div(divisor)
                };
                self.push(value)?;
            }
            0x05 => {
                self.charge(GAS_LOW)?;
                let dividend = self.pop()?;
                let divisor = self.pop()?;
                self.push(signed_div(dividend, divisor))?;
            }
            0x06 => {
                self.charge(GAS_LOW)?;
                let dividend = self.pop()?;
                let divisor = self.pop()?;
                let value = if divisor.is_zero() {
                    U256::ZERO
                } else {
                    dividend.wrapping_rem(divisor)
                };
                self.push(value)?;
            }
            0x07 => {
                self.charge(GAS_LOW)?;
                let dividend = self.pop()?;
                let divisor = self.pop()?;
                self.push(signed_mod(dividend, divisor))?;
            }
            0x08 => {
                self.charge(GAS_MID)?;
                let a = self.pop()?;
                let b = self.pop()?;
                let modulus = self.pop()?;
                let value = if modulus.is_zero() {
                    U256::ZERO
                } else {
                    add_mod(a, b, modulus)
                };
                self.push(value)?;
            }
            0x09 => {
                self.charge(GAS_MID)?;
                let a = self.pop()?;
                let b = self.pop()?;
                let modulus = self.pop()?;
                let value = if modulus.is_zero() {
                    U256::ZERO
                } else {
                    mul_mod(a, b, modulus)
                };
                self.push(value)?;
            }
            0x0a => {
                let base = self.pop()?;
                let exponent = self.pop()?;
                let exponent_bytes = byte_len(exponent) as u64;
                self.charge(GAS_HIGH.saturating_add(50u64.saturating_mul(exponent_bytes)))?;
                self.push(wrapping_pow(base, exponent))?;
            }
            0x0b => {
                self.charge(GAS_LOW)?;
                let index = self.pop()?;
                let value = self.pop()?;
                self.push(sign_extend(index, value))?;
            }
            0x10 => {
                self.charge(GAS_VERY_LOW)?;
                let left = self.pop()?;
                let right = self.pop()?;
                self.push(bool_word(left < right))?;
            }
            0x11 => {
                self.charge(GAS_VERY_LOW)?;
                let left = self.pop()?;
                let right = self.pop()?;
                self.push(bool_word(left > right))?;
            }
            0x12 => {
                self.charge(GAS_VERY_LOW)?;
                let left = self.pop()?;
                let right = self.pop()?;
                self.push(bool_word(signed_lt(left, right)))?;
            }
            0x13 => {
                self.charge(GAS_VERY_LOW)?;
                let left = self.pop()?;
                let right = self.pop()?;
                self.push(bool_word(signed_lt(right, left)))?;
            }
            0x14 => {
                self.charge(GAS_VERY_LOW)?;
                let right = self.pop()?;
                let left = self.pop()?;
                self.push(bool_word(left == right))?;
            }
            0x15 => {
                self.charge(GAS_VERY_LOW)?;
                let value = self.pop()?;
                self.push(bool_word(value.is_zero()))?;
            }
            0x16 => {
                self.charge(GAS_VERY_LOW)?;
                let right = self.pop()?;
                let left = self.pop()?;
                self.push(left & right)?;
            }
            0x17 => {
                self.charge(GAS_VERY_LOW)?;
                let right = self.pop()?;
                let left = self.pop()?;
                self.push(left | right)?;
            }
            0x18 => {
                self.charge(GAS_VERY_LOW)?;
                let right = self.pop()?;
                let left = self.pop()?;
                self.push(left ^ right)?;
            }
            0x19 => {
                self.charge(GAS_VERY_LOW)?;
                let value = self.pop()?;
                self.push(!value)?;
            }
            0x1a => {
                self.charge(GAS_VERY_LOW)?;
                let index = self.pop()?;
                let value = self.pop()?;
                self.push(byte_at(index, value))?;
            }
            0x1b => {
                self.charge(GAS_VERY_LOW)?;
                let shift = self.pop()?;
                let value = self.pop()?;
                self.push(shl(value, shift))?;
            }
            0x1c => {
                self.charge(GAS_VERY_LOW)?;
                let shift = self.pop()?;
                let value = self.pop()?;
                self.push(shr(value, shift))?;
            }
            0x1d => {
                self.charge(GAS_VERY_LOW)?;
                let shift = self.pop()?;
                let value = self.pop()?;
                self.push(sar(value, shift))?;
            }
            0x20 => {
                let offset = self.pop()?;
                let len = self.pop()?;
                let word_cost = word_cost(len, GAS_SHA3_WORD);
                let (offset, len) = self.charge_memory_op(GAS_SHA3, offset, len, word_cost)?;
                let data = self.read_memory(offset, len);
                let hash = keccak256(data);
                self.push(u256_from_be_bytes(hash.as_slice()))?;
            }
            0x30 => {
                self.charge(GAS_BASE)?;
                self.push(self.context.address)?;
            }
            0x31 => {
                self.charge(GAS_BASE)?;
                let _address = self.pop()?;
                self.push(U256::ZERO)?;
            }
            0x32 => {
                self.charge(GAS_BASE)?;
                self.push(self.context.origin)?;
            }
            0x33 => {
                self.charge(GAS_BASE)?;
                self.push(self.context.caller)?;
            }
            0x34 => {
                self.charge(GAS_BASE)?;
                self.push(self.context.call_value)?;
            }
            0x35 => {
                self.charge(GAS_VERY_LOW)?;
                let offset = self.pop()?;
                let start = u256_to_usize_lossy(offset);
                let mut bytes = [0u8; 32];
                for (index, byte) in bytes.iter_mut().enumerate() {
                    *byte = self
                        .context
                        .calldata
                        .get(start.saturating_add(index))
                        .copied()
                        .unwrap_or(0);
                }
                self.push(u256_from_be_bytes(&bytes))?;
            }
            0x36 => {
                self.charge(GAS_BASE)?;
                self.push(U256::from(self.context.calldata.len() as u64))?;
            }
            0x37 => {
                let memory_offset = self.pop()?;
                let data_offset = self.pop()?;
                let len = self.pop()?;
                let copy_cost = word_cost(len, GAS_COPY_WORD);
                let (memory_offset, len) =
                    self.charge_memory_op(GAS_VERY_LOW, memory_offset, len, copy_cost)?;
                let data_offset = u256_to_usize_lossy(data_offset);
                let data = copy_padded(&self.context.calldata, data_offset, len);
                self.write_memory(memory_offset, &data);
            }
            0x38 => {
                self.charge(GAS_BASE)?;
                self.push(U256::from(self.code.len() as u64))?;
            }
            0x39 => {
                let memory_offset = self.pop()?;
                let code_offset = self.pop()?;
                let len = self.pop()?;
                let copy_cost = word_cost(len, GAS_COPY_WORD);
                let (memory_offset, len) =
                    self.charge_memory_op(GAS_VERY_LOW, memory_offset, len, copy_cost)?;
                let code_offset = u256_to_usize_lossy(code_offset);
                let data = copy_padded(&self.code, code_offset, len);
                self.write_memory(memory_offset, &data);
            }
            0x3a => {
                self.charge(GAS_BASE)?;
                self.push(self.context.gas_price)?;
            }
            0x3d => {
                self.charge(GAS_BASE)?;
                self.push(U256::ZERO)?;
            }
            0x3e => {
                let memory_offset = self.pop()?;
                let data_offset = self.pop()?;
                let len = self.pop()?;
                if !len.is_zero() || !data_offset.is_zero() {
                    return Err(Status::ReturnDataOutOfBounds);
                }
                let copy_cost = word_cost(len, GAS_COPY_WORD);
                self.charge_memory_op(GAS_VERY_LOW, memory_offset, len, copy_cost)?;
            }
            0x40 => {
                self.charge(20)?;
                let _block_number = self.pop()?;
                self.push(U256::ZERO)?;
            }
            0x41 => {
                self.charge(GAS_BASE)?;
                self.push(self.context.coinbase)?;
            }
            0x42 => {
                self.charge(GAS_BASE)?;
                self.push(self.context.timestamp)?;
            }
            0x43 => {
                self.charge(GAS_BASE)?;
                self.push(self.context.block_number)?;
            }
            0x44 => {
                self.charge(GAS_BASE)?;
                self.push(self.context.prevrandao)?;
            }
            0x45 => {
                self.charge(GAS_BASE)?;
                self.push(self.context.gas_limit)?;
            }
            0x48 => {
                self.charge(GAS_BASE)?;
                self.push(self.context.base_fee)?;
            }
            0x50 => {
                self.charge(GAS_BASE)?;
                self.pop()?;
            }
            0x51 => {
                let offset = self.pop()?;
                let (offset, len) =
                    self.charge_memory_op(GAS_VERY_LOW, offset, U256::from(32u8), 0)?;
                let bytes = self.read_memory(offset, len);
                self.push(u256_from_be_bytes(&bytes))?;
            }
            0x52 => {
                let offset = self.pop()?;
                let value = self.pop()?;
                let (offset, _) =
                    self.charge_memory_op(GAS_VERY_LOW, offset, U256::from(32u8), 0)?;
                self.write_memory(offset, &u256_to_be_bytes(value));
            }
            0x53 => {
                let offset = self.pop()?;
                let value = self.pop()?;
                let (offset, _) = self.charge_memory_op(GAS_VERY_LOW, offset, U256::ONE, 0)?;
                let byte = u256_to_be_bytes(value)[31];
                self.write_memory(offset, &[byte]);
            }
            0x54 => {
                let key = self.pop()?;
                let cold = !self.accessed_storage.contains(&key);
                self.charge(if cold { GAS_SLOAD_COLD } else { GAS_SLOAD_WARM })?;
                if cold {
                    self.accessed_storage.insert(key);
                }
                let value = self.storage.get(&key).copied().unwrap_or_default();
                self.push(value)?;
            }
            0x55 => {
                let key = self.pop()?;
                let value = self.pop()?;
                let current = self.storage.get(&key).copied().unwrap_or_default();
                let original = self.original_storage.get(&key).copied().unwrap_or_default();
                let cold = !self.accessed_storage.contains(&key);
                let dynamic_cost = if value != current && original == current {
                    if original.is_zero() {
                        GAS_SSTORE_SET_WITHOUT_LOAD
                    } else {
                        GAS_SSTORE_RESET_WITHOUT_COLD
                    }
                } else {
                    0
                };
                let total = GAS_SSTORE_STATIC
                    .saturating_add(dynamic_cost)
                    .saturating_add(if cold { GAS_SSTORE_COLD } else { 0 });
                self.charge(total)?;
                if cold {
                    self.accessed_storage.insert(key);
                }
                if value.is_zero() {
                    self.storage.remove(&key);
                } else {
                    self.storage.insert(key, value);
                }
            }
            0x56 => {
                self.charge(GAS_MID)?;
                let destination = self.pop()?;
                self.jump_to(destination)?;
            }
            0x57 => {
                self.charge(GAS_HIGH)?;
                let destination = self.pop()?;
                let condition = self.pop()?;
                if !condition.is_zero() {
                    self.jump_to(destination)?;
                }
            }
            0x58 => {
                self.charge(GAS_BASE)?;
                self.push(U256::from(opcode_pc as u64))?;
            }
            0x59 => {
                self.charge(GAS_BASE)?;
                self.push(U256::from(self.memory.len() as u64))?;
            }
            0x5a => {
                self.charge(GAS_BASE)?;
                self.push(U256::from(self.gas_remaining))?;
            }
            0x5b => {
                self.charge(GAS_JUMP_DEST)?;
            }
            0x5f => {
                self.charge(GAS_BASE)?;
                self.push(U256::ZERO)?;
            }
            0x60..=0x7f => {
                self.charge(GAS_VERY_LOW)?;
                let width = usize::from(op - 0x5f);
                let mut value = U256::ZERO;
                for index in 0..width {
                    let byte = self
                        .code
                        .get(self.pc.saturating_add(index))
                        .copied()
                        .unwrap_or(0);
                    value = (value << 8usize) | U256::from(byte);
                }
                self.pc = self.pc.saturating_add(width);
                self.push(value)?;
            }
            0x80..=0x8f => {
                self.charge(GAS_VERY_LOW)?;
                let depth = usize::from(op - 0x7f);
                if self.stack.len() < depth {
                    return Err(Status::StackUnderflow);
                }
                let value = self.stack[self.stack.len() - depth];
                self.push(value)?;
            }
            0x90..=0x9f => {
                self.charge(GAS_VERY_LOW)?;
                let depth = usize::from(op - 0x8f);
                if self.stack.len() <= depth {
                    return Err(Status::StackUnderflow);
                }
                let top = self.stack.len() - 1;
                let other = top - depth;
                self.stack.swap(top, other);
            }
            0xf3 | 0xfd => {
                let offset = self.pop()?;
                let len = self.pop()?;
                let (offset, len) = self.charge_memory_op(0, offset, len, 0)?;
                self.output = self.read_memory(offset, len);
                if op == 0xf3 {
                    self.status = Status::Returned;
                } else {
                    self.rollback_storage();
                    self.status = Status::Reverted;
                }
            }
            0xfe => {
                self.charge(0)?;
                return Err(Status::InvalidOpcode(op));
            }
            0x46
            | 0x47
            | 0x49..=0x4f
            | 0x3b
            | 0x3c
            | 0x3f
            | 0x5c..=0x5e
            | 0xa0..=0xa4
            | 0xf0..=0xf2
            | 0xf4..=0xf5
            | 0xfa..=0xfc
            | 0xff => {
                return Err(Status::UnsupportedOpcode(op));
            }
            _ => return Err(Status::InvalidOpcode(op)),
        }

        Ok(())
    }

    fn rollback_storage(&mut self) {
        self.storage = self.original_storage.clone();
    }

    fn push(&mut self, value: U256) -> Result<(), Status> {
        if self.stack.len() >= STACK_LIMIT {
            return Err(Status::StackOverflow);
        }
        self.stack.push(value);
        Ok(())
    }

    fn pop(&mut self) -> Result<U256, Status> {
        self.stack.pop().ok_or(Status::StackUnderflow)
    }

    fn charge(&mut self, amount: u64) -> Result<(), Status> {
        if amount > self.gas_remaining {
            self.gas_remaining = 0;
            return Err(Status::OutOfGas);
        }
        self.gas_remaining -= amount;
        Ok(())
    }

    fn jump_to(&mut self, destination: U256) -> Result<(), Status> {
        let destination = u256_to_usize_exact(destination).ok_or(Status::InvalidJump)?;
        if !self.jumpdests.contains(&destination) {
            return Err(Status::InvalidJump);
        }
        self.pc = destination;
        Ok(())
    }

    fn charge_memory_op(
        &mut self,
        base_gas: u64,
        offset: U256,
        len: U256,
        additional_gas: u64,
    ) -> Result<(usize, usize), Status> {
        if len.is_zero() {
            self.charge(base_gas.saturating_add(additional_gas))?;
            return Ok((0, 0));
        }

        let offset128 = u256_to_u128_saturating(offset);
        let len128 = u256_to_u128_saturating(len);
        let end128 = offset128.saturating_add(len128);
        let new_cost = memory_cost(end128);
        let old_cost = memory_cost(self.memory.len() as u128);
        let expansion_cost = new_cost.saturating_sub(old_cost);
        let total = base_gas
            .saturating_add(additional_gas)
            .saturating_add(expansion_cost);
        self.charge(total)?;

        let offset = usize::try_from(offset128).map_err(|_| Status::OutOfGas)?;
        let len = usize::try_from(len128).map_err(|_| Status::OutOfGas)?;
        let end = offset.checked_add(len).ok_or(Status::OutOfGas)?;
        self.expand_memory(end);
        Ok((offset, len))
    }

    fn expand_memory(&mut self, end: usize) {
        let words = end.div_ceil(32);
        let size = words.saturating_mul(32);
        if size > self.memory.len() {
            self.memory.resize(size, 0);
        }
    }

    fn read_memory(&self, offset: usize, len: usize) -> Vec<u8> {
        if len == 0 {
            return Vec::new();
        }
        self.memory[offset..offset + len].to_vec()
    }

    fn write_memory(&mut self, offset: usize, data: &[u8]) {
        if data.is_empty() {
            return;
        }
        self.memory[offset..offset + data.len()].copy_from_slice(data);
    }
}

pub fn execute(code: Vec<u8>, gas_limit: u64) -> ExecutionResult {
    Machine::new(code, gas_limit).run()
}

fn find_jumpdests(code: &[u8]) -> HashSet<usize> {
    let mut destinations = HashSet::new();
    let mut pc = 0usize;
    while pc < code.len() {
        let op = code[pc];
        if op == 0x5b {
            destinations.insert(pc);
        }
        pc = pc.saturating_add(1);
        if (0x60..=0x7f).contains(&op) {
            pc = pc.saturating_add(usize::from(op - 0x5f));
        }
    }
    destinations
}

fn bool_word(value: bool) -> U256 {
    if value {
        U256::ONE
    } else {
        U256::ZERO
    }
}

fn memory_cost(size: u128) -> u64 {
    if size == 0 {
        return 0;
    }
    let words = size.div_ceil(32);
    let linear = words.saturating_mul(3);
    let quadratic = words.saturating_mul(words) / 512;
    linear.saturating_add(quadratic).min(u64::MAX as u128) as u64
}

fn word_cost(len: U256, cost_per_word: u64) -> u64 {
    let len = u256_to_u128_saturating(len);
    let words = len.div_ceil(32);
    words
        .saturating_mul(cost_per_word as u128)
        .min(u64::MAX as u128) as u64
}

fn byte_len(value: U256) -> usize {
    let bytes = u256_to_be_bytes(value);
    bytes
        .iter()
        .position(|byte| *byte != 0)
        .map_or(0, |first| 32 - first)
}

fn u256_to_u128_saturating(value: U256) -> u128 {
    let limbs = value.as_limbs();
    if limbs[2] != 0 || limbs[3] != 0 {
        return u128::MAX;
    }
    ((limbs[1] as u128) << 64) | limbs[0] as u128
}

fn u256_to_usize_exact(value: U256) -> Option<usize> {
    let limbs = value.as_limbs();
    if limbs[1] != 0 || limbs[2] != 0 || limbs[3] != 0 {
        return None;
    }
    usize::try_from(limbs[0]).ok()
}

fn u256_to_usize_lossy(value: U256) -> usize {
    u256_to_usize_exact(value).unwrap_or(usize::MAX)
}

fn u256_to_be_bytes(value: U256) -> [u8; 32] {
    let limbs = value.as_limbs();
    let mut bytes = [0u8; 32];
    for index in 0..4 {
        bytes[index * 8..(index + 1) * 8].copy_from_slice(&limbs[3 - index].to_be_bytes());
    }
    bytes
}

fn u256_from_be_bytes(bytes: &[u8]) -> U256 {
    debug_assert!(bytes.len() <= 32);
    let mut value = U256::ZERO;
    for byte in bytes {
        value = (value << 8usize) | U256::from(*byte);
    }
    value
}

fn sign_bit() -> U256 {
    U256::ONE << 255usize
}

fn is_negative(value: U256) -> bool {
    value & sign_bit() != U256::ZERO
}

fn abs_signed(value: U256) -> U256 {
    if is_negative(value) {
        (!value).wrapping_add(U256::ONE)
    } else {
        value
    }
}

fn negate_signed(value: U256) -> U256 {
    (!value).wrapping_add(U256::ONE)
}

fn signed_div(dividend: U256, divisor: U256) -> U256 {
    if divisor.is_zero() {
        return U256::ZERO;
    }
    let negative = is_negative(dividend) ^ is_negative(divisor);
    let magnitude = abs_signed(dividend).wrapping_div(abs_signed(divisor));
    if negative {
        negate_signed(magnitude)
    } else {
        magnitude
    }
}

fn signed_mod(dividend: U256, divisor: U256) -> U256 {
    if divisor.is_zero() {
        return U256::ZERO;
    }
    let magnitude = abs_signed(dividend).wrapping_rem(abs_signed(divisor));
    if is_negative(dividend) {
        negate_signed(magnitude)
    } else {
        magnitude
    }
}

fn signed_key(value: U256) -> U256 {
    value ^ sign_bit()
}

fn signed_lt(left: U256, right: U256) -> bool {
    signed_key(left) < signed_key(right)
}

fn wrapping_pow(mut base: U256, mut exponent: U256) -> U256 {
    let mut result = U256::ONE;
    while !exponent.is_zero() {
        if exponent & U256::ONE == U256::ONE {
            result = result.wrapping_mul(base);
        }
        exponent >>= 1usize;
        if !exponent.is_zero() {
            base = base.wrapping_mul(base);
        }
    }
    result
}

fn shl(value: U256, shift: U256) -> U256 {
    match u256_to_usize_exact(shift) {
        Some(shift) if shift < 256 => value << shift,
        _ => U256::ZERO,
    }
}

fn shr(value: U256, shift: U256) -> U256 {
    match u256_to_usize_exact(shift) {
        Some(shift) if shift < 256 => value >> shift,
        _ => U256::ZERO,
    }
}

fn sar(value: U256, shift: U256) -> U256 {
    let shift = match u256_to_usize_exact(shift) {
        Some(shift) if shift < 256 => shift,
        _ => {
            return if is_negative(value) {
                U256::MAX
            } else {
                U256::ZERO
            }
        }
    };

    if is_negative(value) {
        !((!value) >> shift)
    } else {
        value >> shift
    }
}

fn byte_at(index: U256, value: U256) -> U256 {
    let Some(index) = u256_to_usize_exact(index) else {
        return U256::ZERO;
    };
    if index >= 32 {
        return U256::ZERO;
    }
    U256::from(u256_to_be_bytes(value)[index])
}

fn sign_extend(index: U256, value: U256) -> U256 {
    let Some(index) = u256_to_usize_exact(index) else {
        return value;
    };
    if index >= 32 {
        return value;
    }

    let sign_bit_index = index * 8 + 7;
    let sign = (value >> sign_bit_index) & U256::ONE;
    let bits_to_keep = sign_bit_index + 1;
    let mask = if bits_to_keep == 256 {
        U256::MAX
    } else {
        (U256::ONE << bits_to_keep).wrapping_sub(U256::ONE)
    };

    if sign == U256::ONE {
        value | !mask
    } else {
        value & mask
    }
}

fn add_mod(a: U256, b: U256, modulus: U256) -> U256 {
    narrow_u512((widen_u256(a) + widen_u256(b)).wrapping_rem(widen_u256(modulus)))
}

fn mul_mod(a: U256, b: U256, modulus: U256) -> U256 {
    narrow_u512((widen_u256(a) * widen_u256(b)).wrapping_rem(widen_u256(modulus)))
}

fn widen_u256(value: U256) -> U512 {
    let limbs = value.as_limbs();
    U512::from_limbs([limbs[0], limbs[1], limbs[2], limbs[3], 0, 0, 0, 0])
}

fn narrow_u512(value: U512) -> U256 {
    let limbs = value.as_limbs();
    U256::from_limbs([limbs[0], limbs[1], limbs[2], limbs[3]])
}

fn copy_padded(data: &[u8], offset: usize, len: usize) -> Vec<u8> {
    let mut output = vec![0u8; len];
    if len == 0 || offset >= data.len() {
        return output;
    }
    let available = data.len() - offset;
    let copy_len = available.min(len);
    output[..copy_len].copy_from_slice(&data[offset..offset + copy_len]);
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_hex(bytecode: &str, gas: u64) -> ExecutionResult {
        execute(hex::decode(bytecode).unwrap(), gas)
    }

    #[test]
    fn arithmetic_uses_top_item_as_left_operand() {
        let result = run_hex("600260030300", 100);
        assert_eq!(result.status, Status::Stopped);
        assert_eq!(result.stack, vec![U256::ONE]);
    }

    #[test]
    fn arithmetic_division_by_zero_returns_zero() {
        let result = run_hex("600060070400", 100);
        assert_eq!(result.status, Status::Stopped);
        assert_eq!(result.stack, vec![U256::ZERO]);
    }

    #[test]
    fn signed_division_rounds_toward_zero() {
        // -7 / 2 == -3
        let result = run_hex("600260076000030500", 200);
        assert_eq!(result.status, Status::Stopped);
        let negative_three = U256::MAX.wrapping_sub(U256::from(2u8));
        assert_eq!(result.stack, vec![negative_three]);
    }

    #[test]
    fn dup_and_swap_manipulate_the_stack() {
        // 1, 2, dup second item, swap top two -> 1, 1, 2 in bottom-to-top order
        let result = run_hex("60016002819000", 200);
        assert_eq!(result.status, Status::Stopped);
        assert_eq!(result.stack, vec![U256::ONE, U256::ONE, U256::from(2u8)]);
    }

    #[test]
    fn memory_store_and_load_round_trip() {
        let result = run_hex("602a60005260005100", 1_000);
        assert_eq!(result.status, Status::Stopped);
        assert_eq!(result.stack, vec![U256::from(42u8)]);
        assert_eq!(result.memory.len(), 32);
    }

    #[test]
    fn memory_expands_in_words() {
        let result = run_hex("600160205300", 1_000);
        assert_eq!(result.status, Status::Stopped);
        assert_eq!(result.memory.len(), 64);
    }

    #[test]
    fn storage_store_and_load_round_trip() {
        let result = run_hex("602a60005560005400", 30_000);
        assert_eq!(result.status, Status::Stopped);
        assert_eq!(result.stack, vec![U256::from(42u8)]);
        assert_eq!(result.storage.get(&U256::ZERO), Some(&U256::from(42u8)));
    }

    #[test]
    fn reverted_and_failed_runs_roll_back_storage() {
        let result = run_hex("602a60005560006000fd", 30_000);
        assert_eq!(result.status, Status::Reverted);
        assert!(result.storage.is_empty());

        let result = run_hex("602a600055fe", 30_000);
        assert_eq!(result.status, Status::InvalidOpcode(0xfe));
        assert!(result.storage.is_empty());
    }

    #[test]
    fn repeated_storage_write_is_warm_and_cheap() {
        let result = run_hex("6001600055600260005500", 30_000);
        assert_eq!(result.status, Status::Stopped);
        assert_eq!(result.gas_used, 22_212);
        assert_eq!(result.storage.get(&U256::ZERO), Some(&U256::from(2u8)));
    }

    #[test]
    fn unconditional_jump_uses_only_real_jumpdests() {
        let result = run_hex("600456005b602a00", 1_000);
        assert_eq!(result.status, Status::Stopped);
        assert_eq!(result.stack, vec![U256::from(42u8)]);
    }

    #[test]
    fn conditional_jump_can_fall_through() {
        let result = run_hex("6000600457602a00", 1_000);
        assert_eq!(result.status, Status::Stopped);
        assert_eq!(result.stack, vec![U256::from(42u8)]);
    }

    #[test]
    fn jumpdest_inside_push_data_is_not_valid() {
        // Jump to the 0x5b immediate byte inside PUSH2 at byte four.
        let result = run_hex("600456615b0000", 1_000);
        assert_eq!(result.status, Status::InvalidJump);
    }

    #[test]
    fn returndatacopy_checks_source_offset_for_empty_copy() {
        let result = run_hex("6000600160003e00", 1_000);
        assert_eq!(result.status, Status::ReturnDataOutOfBounds);
        assert!(result.memory.is_empty());

        let result = run_hex("6001600060003e00", 1_000);
        assert_eq!(result.status, Status::ReturnDataOutOfBounds);
        assert!(result.memory.is_empty());

        let result = run_hex("6000600060003e00", 1_000);
        assert_eq!(result.status, Status::Stopped);
    }

    #[test]
    fn return_outputs_memory_range() {
        let result = run_hex("602a60005260206000f3", 1_000);
        assert_eq!(result.status, Status::Returned);
        assert_eq!(result.output.len(), 32);
        assert_eq!(result.output[31], 42);
    }

    #[test]
    fn gaslimit_and_prevrandao_read_their_own_context_fields() {
        let context = Context {
            prevrandao: U256::from(11u8),
            gas_limit: U256::from(22u8),
            ..Context::default()
        };
        let mut machine = Machine::with_context(hex::decode("444500").unwrap(), 1_000, context);
        let result = machine.run();
        assert_eq!(result.status, Status::Stopped);
        assert_eq!(result.stack, vec![U256::from(11u8), U256::from(22u8)]);
    }

    #[test]
    fn balance_and_blockhash_pop_their_operands() {
        for bytecode in ["60003100", "60004000"] {
            let result = run_hex(bytecode, 1_000);
            assert_eq!(result.status, Status::Stopped);
            assert_eq!(result.stack, vec![U256::ZERO]);
        }

        for bytecode in ["3100", "4000"] {
            let result = run_hex(bytecode, 1_000);
            assert_eq!(result.status, Status::StackUnderflow);
        }
    }

    #[test]
    fn out_of_gas_consumes_remaining_gas() {
        let result = run_hex("6001600101", 5);
        assert_eq!(result.status, Status::OutOfGas);
        assert_eq!(result.gas_remaining, 0);
    }

    #[test]
    fn exceptional_halts_consume_remaining_gas() {
        for bytecode in ["fe", "600056", "01"] {
            let result = run_hex(bytecode, 1_000);
            assert!(matches!(
                result.status,
                Status::InvalidOpcode(_) | Status::InvalidJump | Status::StackUnderflow
            ));
            assert_eq!(result.gas_remaining, 0);
        }
    }

    #[test]
    fn incomplete_push_is_zero_padded() {
        let result = run_hex("6101", 100);
        assert_eq!(result.status, Status::Stopped);
        assert_eq!(result.stack, vec![U256::from(0x0100u16)]);
    }

    #[test]
    fn sha3_hashes_memory() {
        let result = run_hex("602a600052602060002000", 2_000);
        assert_eq!(result.status, Status::Stopped);
        let expected = keccak256(result.memory);
        assert_eq!(result.stack, vec![u256_from_be_bytes(expected.as_slice())]);
    }
}
