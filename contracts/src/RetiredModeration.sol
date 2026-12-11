// SPDX-License-Identifier: MIT
pragma solidity ^0.8.28;

import {ModerationAuthority} from "./ModerationAuthority.sol";

/// @notice An inert activation target: no case creation, custody or forwarding.
/// Existing registered versions keep their original completion rights.
/// The authorizer can still propose another version under the authority's delay.
contract RetiredModeration {
    ModerationAuthority public immutable authority;
    address public immutable stakes;
    address public immutable index;
    address public immutable token;
    bytes32 public constant rulesHash = keccak256("moderation-retired-v1");

    error UnboundAuthority();

    constructor(ModerationAuthority authority_) {
        authority = authority_;
        stakes = authority_.stakes();
        index = authority_.index();
        token = authority_.token();
        if (stakes == address(0) || index == address(0)) revert UnboundAuthority();
    }
}
