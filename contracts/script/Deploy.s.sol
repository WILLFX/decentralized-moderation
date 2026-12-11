// SPDX-License-Identifier: MIT
pragma solidity ^0.8.28;

import {Script} from "forge-std/Script.sol";
import {ModerationAuthority} from "../src/ModerationAuthority.sol";
import {StakeRegistry} from "../src/StakeRegistry.sol";
import {IndexRegistry} from "../src/IndexRegistry.sol";
import {Moderation} from "../src/Moderation.sol";
import {RetiredModeration} from "../src/RetiredModeration.sol";

/// @notice Prepare a registry family or a replacement moderation version. Does not borrow the deployer's identity
/// as authorizer, bind registries on behalf of the multisig, or bypass its delay.
contract Deploy is Script {
    struct Stack {
        ModerationAuthority authority;
        StakeRegistry stakes;
        IndexRegistry index;
        Moderation moderation;
    }
    error InvalidParameters();
    error BadParams(string what);
    error NotLinked(string what);

    function run(Moderation.Config memory cfg, uint256 stakeAmount, address authorizer, uint256 noticePeriod)
        public virtual
        returns (Stack memory s)
    {
        vm.startBroadcast();
        s = deploy(cfg, stakeAmount, authorizer, noticePeriod);
        vm.stopBroadcast();
    }

    function deploy(Moderation.Config memory cfg, uint256 stakeAmount, address authorizer, uint256 noticePeriod)
        public virtual returns (Stack memory s)
    {
        _validateConfig(cfg);
        if (cfg.stakes != address(0) || cfg.index != address(0)) revert InvalidParameters();
        s.authority = new ModerationAuthority(authorizer, noticePeriod, cfg.token, stakeAmount);
        s.stakes = new StakeRegistry(s.authority);
        s.index = new IndexRegistry(s.authority);
        cfg.stakes = address(s.stakes);
        cfg.index = address(s.index);
        s.moderation = new Moderation(cfg, s.authority);
        // Deliberately inactive: authorizer must bind, propose the reviewed runtime
        // hash, and wait the full notice period. Activation is then permissionless.
    }
    /// Deploy only the next logic version. Registry custody and old cases stay in place.
    function runVersion(Moderation.Config memory cfg, ModerationAuthority authority_)
        public virtual returns (Moderation version)
    {
        vm.startBroadcast();
        version = deployVersion(cfg, authority_);
        vm.stopBroadcast();
    }

    function deployVersion(Moderation.Config memory cfg, ModerationAuthority authority_)
        public virtual returns (Moderation version)
    {
        _validateConfig(cfg);
        if (cfg.stakes == address(0) || cfg.index == address(0)
            || cfg.stakes != authority_.stakes() || cfg.index != authority_.index()
            || cfg.token != authority_.token()) revert InvalidParameters();
        version = new Moderation(cfg, authority_);
        verify(Stack(authority_, StakeRegistry(cfg.stakes), IndexRegistry(cfg.index), version));
        // No binding, proposal or activation here. The existing authorizer and delay still apply.
    }

    /// Prepare only. The old authority's authorizer must propose this exact runtime;
    /// activation after its notice period retires admission, not existing cases.
    function runRetirement(ModerationAuthority oldAuthority) public returns (RetiredModeration retired) {
        vm.startBroadcast();
        retired = new RetiredModeration(oldAuthority);
        vm.stopBroadcast();
    }

    function _validateConfig(Moderation.Config memory cfg) internal view {
        if (cfg.guidelinesVersion == 0) revert BadParams("guidelinesVersion");
        if (cfg.guidelinesHash == bytes32(0)) revert BadParams("guidelinesHash");
        if (cfg.guidelinesHash != keccak256(bytes(vm.readFile("../MODERATION_GUIDELINES.md"))))
            revert BadParams("guidelinesHash does not match MODERATION_GUIDELINES.md");
        if (cfg.seedLag == 0 || cfg.seedLag >= 250 || cfg.minRevealsPerCommittee == 0
            || cfg.commitWindow != 15 minutes || cfg.maxWaitForThird != 30 minutes) {
            revert InvalidParameters();
        }
    }

    function defaults(address token) public view returns (Moderation.Config memory) {
        return Moderation.Config(token, address(0), address(0), 15 minutes, 30 minutes,
            1 hours, 30 minutes, 8 days, 2, 1e14, 3, 1,
            keccak256(bytes(vm.readFile("../MODERATION_GUIDELINES.md"))));
    }

    /// Check after the authorizer has bound the registries; activation is separate.
    function verify(Stack memory s) public view {
        if (address(s.moderation.stakes()) != address(s.stakes)) revert NotLinked("moderation->stakes");
        if (address(s.moderation.index()) != address(s.index)) revert NotLinked("moderation->index");
        if (address(s.stakes.authority()) != address(s.authority)) revert NotLinked("stakes->authority");
        if (address(s.index.authority()) != address(s.authority)) revert NotLinked("index->authority");
        if (address(s.moderation.authority()) != address(s.authority)) revert NotLinked("moderation->authority");
        if (s.authority.stakes() != address(s.stakes)) revert NotLinked("authority->stakes");
        if (s.authority.index() != address(s.index)) revert NotLinked("authority->index");
        if (address(s.moderation.token()) != address(s.stakes.token())) revert NotLinked("token mismatch");
    }
}
