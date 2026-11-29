# Solidity fixture

`Tiny.bin-runtime` is generated from `Tiny.sol` with solc `0.8.30+commit.73712a01` using:

```sh
solc --optimize --metadata-hash none --bin-runtime -o tests/fixtures tests/fixtures/Tiny.sol
```

The disabled metadata hash makes the runtime bytecode reproducible independent of the source file's absolute path. Regenerate and commit the fixture whenever `Tiny.sol` or the compiler settings change.
