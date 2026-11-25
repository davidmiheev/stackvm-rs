// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;

contract Tiny {
    uint256 public count;

    function add(uint256 value) external returns (uint256) {
        count += value;
        return count;
    }
}
