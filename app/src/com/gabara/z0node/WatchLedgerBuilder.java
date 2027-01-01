package com.gabara.z0node;

/**
 * v3.2.0 Phase 1: builds the exact-integer ledger of {@code run/watch.snapshot.json} from one
 * watch-only {@code get_balance} reply, the bounded incoming {@code get_transfers} list and the
 * separately verified bond cache, with fail-closed cross-checks. Pure Java, no Android imports.
 *
 * Mapping (viewwatch snapshot contract, section 3.1):
 *   spendable_atoms   = get_balance.unlocked
 *   immature_atoms    = get_balance.immature + get_balance.confirming   (immature rewards /
 *                       confirming incoming outputs are not spendable yet)
 *   bonded_atoms      = bond cache sum (0 with bondsKnown=false: withheld by the dashboard)
 *   bond_count        = bond cache rows (0 with bondsKnown=false)
 *   pending_change_atoms = 0 (a watch-only wallet has no sent payments or change; never fabricated)
 *   pending_out_atoms = get_balance.pending_out
 *   deposits_atoms    = sum of incoming "payment" transfers (history counter, spent or not)
 *   mining_rewards_atoms = sum of incoming "miner" transfers (history counter)
 *   staking_rewards_atoms = sum of claimed atoms in the bond cache (the full view key cannot
 *                       see staking claim notes; 0 with bondsKnown=false)
 *   mining_rewards_immature_atoms = sum of unspent incoming "miner" notes whose
 *                       height + reward maturity > scan height (exact when the node reports the
 *                       reward maturity; legacy single-kind heuristic only when it does not)
 *   staking_rewards_immature_atoms = sum of unspent staking claim notes in the verified
 *                       claim cache whose height + reward maturity > scan height (on a legacy
 *                       node that does not report reward_maturity the validated cache's own
 *                       maturity is used; with no cache the legacy single-kind fallback
 *                       attributes reward-only immature balance to staking when the wallet has
 *                       staking rewards and no mining rewards; 0 when a legacy wallet has no
 *                       staking rewards). A present cache that is malformed (even while
 *                       bondsKnown=false) or does not match the bond cache height / node
 *                       reward maturity fails the whole ledger cross-check, so no snapshot is
 *                       written and the previous one is kept
 *   note_count        = incoming transfers with spent == false
 *
 * Cross-checks (any failure -> Ledger.error, no snapshot is written): watch_only == true,
 * unlocked + immature + confirming <= balance, by_role sum == balance, sum of unspent incoming
 * notes == balance, pending_out <= balance, a present claim cache is well-formed and matches
 * the bond cache height and the node reward maturity, staking immature <= claimed, every value
 * an exact integer below 2^53, counts fit a u32, heights > 0 and identical across the replies.
 */
final class WatchLedgerBuilder {
    private WatchLedgerBuilder() {
    }

    /** The twelve ledger integers (plus an error reason; error == null means valid). */
    static final class Ledger {
        public long spendableAtoms;
        public long immatureAtoms;
        public long bondedAtoms;
        public long bondCount;
        public long pendingChangeAtoms;
        public long pendingOutAtoms;
        public long depositsAtoms;
        public long miningRewardsAtoms;
        public long stakingRewardsAtoms;
        public long miningRewardsImmatureAtoms;
        public long stakingRewardsImmatureAtoms;
        public long noteCount;
        public String error;

        public boolean ok() {
            return error == null;
        }
    }

    static Ledger err(String reason) {
        Ledger l = new Ledger();
        l.error = reason;
        return l;
    }

    static boolean addFits(long a, long b) {
        if (a < 0 || b < 0) return false;
        long s = a + b;
        return s >= 0 && s < WatchPolicy.MAX_ATOMS;
    }

    static Ledger build(WatchRpcJson.Balance b, WatchRpcJson.TransfersPage t, WatchBonds.Bonds bonds, boolean bondsKnown) {
        return build(b, t, bonds, bondsKnown, null, 0);
    }

    static Ledger build(WatchRpcJson.Balance b, WatchRpcJson.TransfersPage t, WatchBonds.Bonds bonds, boolean bondsKnown,
                        WatchBonds.Staking staking, long nodeRewardMaturity) {
        if (b == null) return err("no balance reply");
        if (t == null) return err("no transfers reply");
        if (!b.watchOnly) return err("balance is not a watch-only wallet");
        if (b.height <= 0) return err("invalid balance height");
        if (t.height != b.height) return err("transfers height does not match the balance height");
        if (b.balance >= WatchPolicy.MAX_ATOMS || b.unlocked >= WatchPolicy.MAX_ATOMS || b.immature >= WatchPolicy.MAX_ATOMS
                || b.confirming >= WatchPolicy.MAX_ATOMS || b.pendingOut >= WatchPolicy.MAX_ATOMS) {
            return err("balance value out of range");
        }
        // unlocked + immature + confirming <= balance (a mature reward note above the anchor is
        // in the by_role totals and in balance but in none of the three buckets: <= is exact).
        if (!addFits(b.unlocked, b.immature)) return err("balance buckets overflow");
        long ripe = b.unlocked + b.immature;
        if (!addFits(ripe, b.confirming)) return err("balance buckets overflow");
        if (ripe + b.confirming > b.balance) return err("spendable + immature + confirming exceeds the balance");
        if (!addFits(b.immature, b.confirming)) return err("immature buckets overflow");
        long immatureAndConfirming = b.immature + b.confirming;
        if (b.pendingOut > b.balance) return err("pending_out exceeds the balance");
        // by_role totals sum to balance (miner, development, staking, founder, launch_reserve, received).
        if (b.byRole == null) return err("balance has no by_role totals");
        long roleSum = 0;
        for (Long v : b.byRole.values()) {
            if (v == null || v.longValue() < 0 || v.longValue() >= WatchPolicy.MAX_ATOMS) return err("by_role value out of range");
            if (!addFits(roleSum, v.longValue())) return err("by_role total overflow");
            roleSum += v.longValue();
        }
        if (roleSum != b.balance) return err("by_role total does not equal the balance");

        long deposits = 0;
        long mining = 0;
        long miningImmatureExact = 0;
        long unspentSum = 0;
        long noteCount = 0;
        long maturity = (nodeRewardMaturity > 0 && nodeRewardMaturity <= WatchPolicy.MAX_U32) ? nodeRewardMaturity : 0;
        for (WatchRpcJson.Transfer x : t.transfers) {
            if (!x.incoming()) return err("unexpected outgoing transfer in a watch-only wallet");
            if (x.height <= 0) return err("incoming transfer without a height");
            if (x.amount < 0 || x.amount >= WatchPolicy.MAX_ATOMS) return err("transfer amount out of range");
            if ("payment".equals(x.kind)) {
                if (!addFits(deposits, x.amount)) return err("deposit counter overflow");
                deposits += x.amount;
            } else if ("miner".equals(x.kind)) {
                if (!addFits(mining, x.amount)) return err("mining reward counter overflow");
                mining += x.amount;
            }
            // development / founder / launch-reserve / staking rows have no snapshot counter;
            // they stay in the balance and the by_role totals only.
            if (!x.spent) {
                if (!addFits(unspentSum, x.amount)) return err("unspent notes overflow");
                unspentSum += x.amount;
                noteCount++;
                if (noteCount > WatchPolicy.MAX_U32) return err("note count out of range");
                if ("miner".equals(x.kind) && maturity > 0) {
                    boolean mature = x.height <= b.height && maturity <= b.height - x.height;
                    if (!mature) {
                        if (!addFits(miningImmatureExact, x.amount)) return err("mining immature rewards overflow");
                        miningImmatureExact += x.amount;
                    }
                }
            }
        }
        if (unspentSum != b.balance) return err("unspent incoming notes do not equal the balance");

        long bonded = 0;
        long bondCount = 0;
        long stakingRewards = 0;
        long stakingImmature = 0;
        boolean stakingExact = false;
        // Reward-maturity buckets. The watch-only balance has no per-kind split, so mining
        // immature is computed from the unspent miner transfer heights and the node's reward
        // maturity; staking claims are invisible to the full view key and come from the
        // signing-wallet claim cache. Only when the node reports no maturity does the legacy
        // single-kind heuristic apply (never both kinds). A present claim cache that is
        // malformed always fails closed, even while the bond cache itself is unknown.
        long rewardImmature = b.immature;
        if (staking != null && staking.present && !staking.valid) return err("staking claim cache malformed");
        if (bondsKnown) {
            if (bonds == null || !bonds.usable()) return err("bond cache marked known but not usable");
            if (bonds.sumAtoms < 0 || bonds.sumAtoms >= WatchPolicy.MAX_ATOMS) return err("bonded total out of range");
            if (bonds.claimedAtoms < 0 || bonds.claimedAtoms >= WatchPolicy.MAX_ATOMS) return err("staking rewards out of range");
            if (bonds.count < 0 || bonds.count > WatchPolicy.MAX_U32) return err("bond count out of range");
            bonded = bonds.sumAtoms;
            bondCount = bonds.count;
            stakingRewards = bonds.claimedAtoms;
            if (staking != null && staking.present) {
                if (!bonds.hasHeader || staking.height != bonds.headerHeight) {
                    return err("staking claim cache does not match the bond cache height");
                }
                if (maturity > 0 && staking.rewardMaturity != maturity) {
                    return err("staking claim cache reward maturity does not match the node");
                }
                // On a legacy node that does not report reward_maturity, a valid claim cache
                // carries the chain maturity itself (validated by parseStaking); use it to
                // compute the staking bucket exactly instead of guessing.
                long effectiveMaturity = maturity > 0 ? maturity : staking.rewardMaturity;
                if (effectiveMaturity > 0) {
                    stakingExact = true;
                    for (WatchBonds.Staking.Claim c : staking.claims) {
                        boolean mature = c.height <= b.height && effectiveMaturity <= b.height - c.height;
                        if (!mature) {
                            if (!addFits(stakingImmature, c.amountAtoms)) return err("staking immature rewards overflow");
                            stakingImmature += c.amountAtoms;
                        }
                    }
                    if (stakingImmature > stakingRewards) return err("staking immature rewards exceed claimed rewards");
                }
            }
        }
        long miningImmature = maturity > 0
                ? miningImmatureExact
                : ((rewardImmature > 0 && mining > 0 && stakingRewards == 0) ? rewardImmature : 0);
        if (maturity == 0 && !stakingExact && rewardImmature > 0 && stakingRewards > 0 && mining == 0) {
            // Legacy fallback (claim cache absent): attribute the reward-only immature balance to
            // the staking bucket when the wallet has staking rewards and no mining rewards.
            stakingImmature = rewardImmature;
        }

        Ledger l = new Ledger();
        l.spendableAtoms = b.unlocked;
        l.immatureAtoms = immatureAndConfirming;
        l.bondedAtoms = bonded;
        l.bondCount = bondCount;
        l.pendingChangeAtoms = 0;
        l.pendingOutAtoms = b.pendingOut;
        l.depositsAtoms = deposits;
        l.miningRewardsAtoms = mining;
        l.stakingRewardsAtoms = stakingRewards;
        l.miningRewardsImmatureAtoms = miningImmature;
        l.stakingRewardsImmatureAtoms = stakingImmature;
        l.noteCount = noteCount;
        if (!ledgerWithinBounds(l)) return err("ledger value out of range");
        return l;
    }

    /** Every atom < 2^53, both counts <= u32 max. */
    static boolean ledgerWithinBounds(Ledger l) {
        if (l == null || l.error != null) return false;
        long[] atoms = {l.spendableAtoms, l.immatureAtoms, l.bondedAtoms, l.pendingChangeAtoms, l.pendingOutAtoms,
                l.depositsAtoms, l.miningRewardsAtoms, l.stakingRewardsAtoms, l.miningRewardsImmatureAtoms,
                l.stakingRewardsImmatureAtoms};
        for (int i = 0; i < atoms.length; i++) {
            if (atoms[i] < 0 || atoms[i] >= WatchPolicy.MAX_ATOMS) return false;
        }
        return l.bondCount >= 0 && l.bondCount <= WatchPolicy.MAX_U32 && l.noteCount >= 0 && l.noteCount <= WatchPolicy.MAX_U32;
    }
}
