# Using the testnet

[Search](#discover-content) · [Publish](#publish-content) · [Review](#moderate-content) · [Remove a listing](#request-removal) · [Resume work](#return-after-an-interruption)

## Discover content

[Open Search](https://weeb-3-model-a.github.io/weeb-3/#/testnet/bzz/a9cf332a706846fc1ba31eb7b288be5384a35c0a441e056c9f8d4174c4012e4a/isolated-search) and enter up to five topics, one per line. You need no wallet. Listings that match more of your topics appear first. Related matches follow exact matches and show the topic that connected them. You can still search for words outside the vocabulary.

Select a result. Search checks whether the listing is still active. Choose **Open content** after the check succeeds. If verification fails, retry. A failed check doesn't mean someone removed the listing. An incomplete search can also miss results.

## Accounts and costs

| Action | What you authorize |
| --- | --- |
| Connect MetaMask | Share an account. No payment. |
| Buy storage on Sepolia | Pay for postage in sBZZ, with test ETH for gas. |
| Submit a case on Chiado | Pay the displayed review fee, at least 0.01 TEST. |
| Stake on Chiado | Deposit 10 TEST. You can reuse that stake across cases. |

Each Chiado transaction also needs test xDAI for gas. An allowance lets a contract spend up to the amount shown. The deposit, purchase or submission is a separate transaction. Check the account, network and amount before signing. [Get test funds](OPERATORS.md#fund-test-accounts).

## Publish content

1. [Open Publisher](https://weeb-3-model-a.github.io/weeb-3/#/testnet/bzz/f78e6cc3c76c506ecef10754410a24281740165513a8eae62b12da0ca63a7f9f/isolated-publisher). In **Editor**, select a file or enter an existing raw Swarm reference. The hosted app checks files up to 256 KiB. Inspect the local file before uploading. Selecting a replacement doesn't publish it.
2. If you need storage, follow the prompt to create, unlock or restore it. Save the encrypted storage backup. Review any Sepolia purchase, save the updated backup when prompted and return to the draft. Storage unlock uses its own passphrase.
3. Upload the file or check the existing reference. Wait for verification. Add a title, description, category, format and one to five topics. Confirm that the description matches the inspected content.
4. Choose **Review publication**. Read the verified guidelines and check the fee. If you switch accounts, review the details again.
5. **Publish description to Swarm** makes the description, topics and optional fields public. Cancelling a later wallet prompt cannot undo that upload. If interrupted, choose **Check previous description** before uploading again.
6. Approve an allowance only if needed, then pay to submit. Follow the receipt beside the action. A confirmed case is **in moderation**. Use **View case** or **My submissions** to see the outcome.

## Request removal

In Publisher, choose **More → Request removal**. Check the original approval contract, case and affected topics before paying. No new upload is needed. An approved removal affects only topics still owned by that approval. A newer listing can remain visible. A decision in either direction costs the review fee. If the initial case ends unresolved, the account that requested removal gets the refund, even when someone else published the listing. Anyone can trigger the transfer and pay the gas.

## Moderate content

[Open Review](https://weeb-3-model-a.github.io/weeb-3/#/testnet/bzz/62cee85f1499b9e5f634afd8770f6c3ba6fc58da7fb0b3b57ff3f22efed3d8cb/isolated-moderator). Use **Browse cases** or **Open case** without a wallet. Connect to check eligibility and **Your work**. The app knows about saved requests and unlocked votes. An empty list can miss work from another browser or account.

1. Inspect the content, description and [guidelines](../MODERATION_GUIDELINES.md). Check safety, accuracy and topic fit. A removal asks whether the listing should stay in the index.
   Review can check raw files up to 256 KiB. For files without a preview, choose **Check file on Swarm** and inspect the verified download in a separate viewer. A matching reference does not make a file safe. Never run it. If you cannot inspect the content, leave the case unvoted.
2. Check eligibility on the case. Your uninterrupted stake must predate the selection block. Eligibility can widen, but staking late cannot qualify you for that group. You can vote once per case. Withdrawing and staking again starts a new eligibility period.
3. Save your decision. Download the encrypted backup and select the saved file so Review can check that it contains this vote. Keep it and its password until settlement.
4. **Commit private vote** records a hidden choice. Check for confirmation. Note when to return. Voting can close earlier as others commit. Monitoring pauses when hidden and stops when closed.
5. Return through **Your work**. Unlock or restore the matching vote. **Reveal** makes your vote and secret public in a second transaction. Both transactions cost gas. Neither requires another stake deposit.

**Return early in the 30-minute reveal window.** Review needs finalized evidence and time for inclusion. A frozen account must still reveal. When a vote is settled, each missed reveal or vote against the final outcome adds eight days of frozen time. You keep the stake.

### After the vote

A preliminary result normally allows one hour for a challenge. Each case permits up to two challenges. An eligible participant who hasn't voted can oppose the result publicly. This costs gas and needs no separate reveal. Each new group must reveal at least three votes for a new draw. If either falls short, the previous result becomes final and the challenger incurs a freeze at settlement.

Optional case operations cost gas and can help a stalled case finish. Once the case closes, **claim or settle** your vote.

- **Final verdict.** Votes matching the final result share the fee. The draw is probabilistic and profit is uncertain.
- **Unresolved.** Revealed votes earn no reward or penalty. A missed reveal still counts. The refund goes to the account that opened the case, which for a removal is the removal requester.
- **Frozen stake.** You cannot make new commitments or challenges. Other unsettled votes or freezes can still prevent withdrawal.

**How the 18 December Chiado release differs from the [pinned v1 text](../MODERATION_GUIDELINES.md)**

The challenge minimum and refund exception above apply even where v1 describes a redraw without new votes or a fee for every removal. The [release record](releases/TESTNET_MVP.md#chiado-deployment) names a founder-controlled Safe. Two of its three signers can propose a replacement contract for future cases. Anyone can activate that exact proposal after ten minutes. Existing cases keep their original contract and guidelines.

## Return after an interruption

| If you stopped during… | Resume here |
| --- | --- |
| Editing | Use **Draft options** to save text before closing the tab. Load the draft, reselect the file if needed and inspect again. |
| Upload | Unlock storage or restore its encrypted backup. Use **Check previous upload** if the result was uncertain. |
| Wallet confirmation | Reconnect the same account. Use **Check payment**, **Saved requests** or Review's transaction history. Check the original request before sending anything else. |
| Voting | Restore the encrypted vote backup with its password. Your wallet and public history cannot recreate the secret. |

**Don't send again while the outcome is uncertain.** A busy tab or missing receipt proves neither success nor failure. Supply a hash only if the app lacks it. Checking never resends a payment.

Keep site data until recovery succeeds. If Publisher history fills, [back up resolved requests](../src/publisher/README.md#saved-requests).

For older work, match the contract as well as the case number. Earlier deployments keep their own records.
