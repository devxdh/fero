use crate::U256;
use crate::crypto::{
    PublicKey,
    Signature,
};
use crate::error::{
    BtcError,
    Result,
};
use crate::sha256::Hash;
use crate::util::MerkleRoot;
use chrono::{
    DateTime,
    Utc,
};
use serde::{
    Deserialize,
    Serialize,
};
use std::cmp::min;
use std::collections::{
    HashMap,
    HashSet,
};
use uuid::Uuid;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Blockchain {
    utxos: HashMap<Hash, (bool, TransactionOutput)>,
    target: U256,
    blocks: Vec<Block>,
    #[serde(default, skip_serializing)]
    mempool: Vec<(DateTime<Utc>, Transaction)>,
}

impl Blockchain {
    pub fn new() -> Self {
        Blockchain {
            utxos: HashMap::new(),
            blocks: vec![],
            target: crate::MIN_TARGET,
            mempool: vec![],
        }
    }

    pub fn utxos(&self) -> &HashMap<Hash, (bool, TransactionOutput)> {
        &self.utxos
    }

    pub fn target(&self) -> U256 {
        self.target
    }

    pub fn blocks(&self) -> impl Iterator<Item = &Block> {
        self.blocks.iter()
    }

    pub fn mempool(&self) -> &[(DateTime<Utc>, Transaction)] {
        &self.mempool
    }

    pub fn block_height(&self) -> u64 {
        self.blocks.len() as u64
    }

    // try to add a new block to the blockchain
    // return an error if it is not valid to insert this
    // block to the blockchain
    pub fn add_block(
        &mut self,
        block: Block,
    ) -> Result<()> {
        // check if the block is valid
        if self.blocks.is_empty() {
            // if this is the first block, check if the
            // block's prev_block_hash is all zeroes
            if block.header.prev_block_hash != Hash::zero() {
                println!("zero hash");
                return Err(BtcError::InvalidBlock);
            }
        } else {
            // if this is not the first block, check if the
            // block's prev_block_hash is the hash of the last block
            let last_block = self.blocks.last().unwrap();

            if block.header.prev_block_hash != last_block.hash() {
                println!("previous hash is wrong");
                return Err(BtcError::InvalidBlock);
            }

            if !block
                .header
                .hash()
                .matches_target(block.header.target)
            {
                println!("does not match target");
                return Err(BtcError::InvalidBlock);
            }

            // check if the block's merkle root is correct
            let calculated_merkle_root =
                MerkleRoot::calculate(&block.transactions);

            if calculated_merkle_root != block.header.merkle_root {
                println!("invalid merkle root");
                return Err(BtcError::InvalidMerkleRoot);
            }

            // check if the block's timestamp is after
            // the last block's timestamp
            if block.header.timestamp <= last_block.header.timestamp {
                return Err(BtcError::InvalidBlock);
            }

            // verify all transactions in the block
            block.verify_transactions(self.block_height(), &self.utxos)?;
        }

        // Remove transactions from mempool that are now in the block
        let block_tx: HashSet<_> = block
            .transactions
            .iter()
            .map(|tx| tx.hash())
            .collect();

        self.mempool
            .retain(|(_, tx)| !block_tx.contains(&tx.hash()));

        self.blocks.push(block);
        self.try_adjust_target();
        Ok(())
    }

    pub fn rebuild_utxos(&mut self) {
        for block in &self.blocks {
            for tx in &block.transactions {
                for input in &tx.inputs {
                    self.utxos
                        .remove(&input.prev_transaction_output_hash);
                }

                for output in tx.outputs.iter() {
                    self.utxos
                        .insert(output.hash(), (false, output.clone()));
                }
            }
        }
    }

    pub fn try_adjust_target(&mut self) {
        if self.blocks.is_empty() {
            return;
        }

        if self.blocks.len() % crate::DIFFICULTY_UPDATE_INTERVAL as usize != 0 {
            return;
        }

        // measure the time it took to mine the last
        // crate::DIFFICULTY_UPDATE_INTERVAL blocks with chrono
        let start_time = self.blocks
            [self.blocks.len() - crate::DIFFICULTY_UPDATE_INTERVAL as usize]
            .header
            .timestamp;

        let end_time = self
            .blocks
            .last()
            .unwrap()
            .header
            .timestamp;

        let time_diff = end_time - start_time;

        // convert time_diff to seconds
        let time_diff_seconds = time_diff.num_seconds();

        // calculate the ideal number of seconds
        let target_seconds =
            crate::IDEAL_BLOCK_TIME * crate::DIFFICULTY_UPDATE_INTERVAL;

        // multiply the current target by actual time divided by ideal time
        let actual_time = U256::from(time_diff_seconds.max(1) as u64);
        let ideal_time = U256::from(target_seconds);
        let new_target = self
            .target
            .saturating_mul(actual_time)
            / ideal_time;

        // clamp new_target to be within the range of
        // 4 * self.target and self.target/4
        let min_bound = self.target / U256::from(4);
        let max_bound = self
            .target
            .saturating_mul(U256::from(4));
        let new_target = new_target.clamp(min_bound, max_bound);

        // if the new target is more than the minimum target,
        // set it to the minimum target
        self.target = min(new_target, crate::MIN_TARGET);
    }

    // add a transaction to mempool
    pub fn add_to_mempool(
        &mut self,
        tx: Transaction,
    ) -> Result<()> {
        // validate transaction before insertion
        // all inputs must match known UTXOS, and must be unique
        let mut known_inputs = HashSet::new();

        for input in &tx.inputs {
            if !self
                .utxos
                .contains_key(&input.prev_transaction_output_hash)
            {
                return Err(BtcError::InvalidTransaction);
            }

            if known_inputs.contains(&input.prev_transaction_output_hash) {
                return Err(BtcError::InvalidTransaction);
            }

            known_inputs.insert(input.prev_transaction_output_hash);
        }

        // check if any of the utxos have pool mark set to true
        // and if so, find the transaction that references them
        // in mempool, remove it, and set all the utxos it references
        // to false
        for input in &tx.inputs {
            if let Some((true, _)) = self
                .utxos
                .get(&input.prev_transaction_output_hash)
            {
                // find the transaction that references the UTXO
                // we are trying to reference
                let referencing_tx = self
                    .mempool
                    .iter()
                    .enumerate()
                    .find(|(_, (_, ftx))| {
                        ftx.inputs
                            .iter()
                            .any(|tx_input| {
                                tx_input.prev_transaction_output_hash
                                    == input.prev_transaction_output_hash
                            })
                    });

                // if we have found one, unmark all of its UTXOs
                if let Some((idx, _)) = referencing_tx {
                    let (_, ref_tx) = self.mempool.remove(idx);

                    for input in &ref_tx.inputs {
                        // set all utxos from this transaction to false
                        self.utxos
                            .entry(input.prev_transaction_output_hash)
                            .and_modify(|(marked, _)| {
                                *marked = false;
                            });
                    }
                } else {
                    // if, somehow, there is no matching transaction,
                    // set this utxo to false
                    self.utxos
                        .entry(input.prev_transaction_output_hash)
                        .and_modify(|(marked, _)| {
                            *marked = false;
                        });
                }
            }
        }

        let all_inputs: u64 = tx
            .inputs
            .iter()
            .map(|input| {
                self.utxos
                    .get(&input.prev_transaction_output_hash)
                    .expect("BUG: impossible")
                    .1
                    .value
            })
            .sum();

        let all_outputs: u64 = tx
            .outputs
            .iter()
            .map(|output| output.value)
            .sum();

        if all_inputs < all_outputs {
            return Err(BtcError::InvalidTransaction);
        }

        for input in &tx.inputs {
            self.utxos
                .entry(input.prev_transaction_output_hash)
                .and_modify(|(marked, _)| {
                    *marked = false;
                });
        }

        // push transaction to mempool and sort ascending by miner fee
        self.mempool
            .push((Utc::now(), tx));
        self.mempool
            .sort_by_key(|(_, tx)| {
                let all_inputs: u64 = tx
                    .inputs
                    .iter()
                    .map(|input| {
                        self.utxos
                            .get(&input.prev_transaction_output_hash)
                            .expect("BUG: impossible")
                            .1
                            .value
                    })
                    .sum();

                let all_outputs: u64 = tx
                    .outputs
                    .iter()
                    .map(|output| output.value)
                    .sum();

                all_inputs - all_outputs
            });

        Ok(())
    }

    // Cleanup mempool - remove transactions older than
    // MAX_MEMPOOL_TRANSACTION_AGE
    pub fn cleanup_mempool(&mut self) {
        let now = Utc::now();
        let mut utxo_hashes_to_unmark: Vec<Hash> = vec![];

        self.mempool
            .retain(|(timestamp, tx)| {
                if now - *timestamp
                    > chrono::Duration::seconds(
                        crate::MAX_MEMPOOL_TRANSACTION_AGE as i64,
                    )
                {
                    // push all utxos to unmark to the vector
                    // so we can unmark them later
                    utxo_hashes_to_unmark.extend(
                        tx.inputs
                            .iter()
                            .map(|input| input.prev_transaction_output_hash),
                    );

                    false
                } else {
                    true
                }
            });

        for hash in utxo_hashes_to_unmark {
            self.utxos
                .entry(hash)
                .and_modify(|(marked, _)| {
                    *marked = false;
                });
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Block {
    pub header: BlockHeader,
    pub transactions: Vec<Transaction>,
}

impl Block {
    pub fn new(
        header: BlockHeader,
        transactions: Vec<Transaction>,
    ) -> Self {
        Block {
            header,
            transactions,
        }
    }

    pub fn hash(&self) -> Hash {
        Hash::hash(self)
    }

    // verify all transactions in a block
    pub fn verify_transactions(
        &self,
        predicted_block_height: u64,
        utxos: &HashMap<Hash, (bool, TransactionOutput)>,
    ) -> Result<()> {
        let mut inputs: HashMap<Hash, TransactionOutput> = HashMap::new();

        // reject completely empty block
        if self.transactions.is_empty() {
            return Err(BtcError::InvalidTransaction);
        }

        self.verify_coinbase_transaction(predicted_block_height, utxos)?;

        for tx in self
            .transactions
            .iter()
            .skip(1)
        {
            let mut input_value = 0;
            let mut output_value = 0;

            for input in &tx.inputs {
                let prev_output = utxos
                    .get(&input.prev_transaction_output_hash)
                    .map(|(_, output)| output);

                if prev_output.is_none() {
                    return Err(BtcError::InvalidTransaction);
                }

                let prev_output = prev_output.unwrap();

                // prevent same-block double-spending
                if inputs.contains_key(&input.prev_transaction_output_hash) {
                    return Err(BtcError::InvalidTransaction);
                }

                // check if the signature is valid
                if !input.signature.verify(
                    &input.prev_transaction_output_hash,
                    &prev_output.pubkey,
                ) {
                    return Err(BtcError::InvalidSignature);
                }

                input_value += prev_output.value;
                inputs.insert(
                    input.prev_transaction_output_hash,
                    prev_output.clone(),
                );
            }

            for output in &tx.outputs {
                output_value += output.value;
            }

            if input_value < output_value {
                return Err(BtcError::InvalidTransaction);
            }
        }

        Ok(())
    }

    fn verify_coinbase_transaction(
        &self,
        predicted_block_height: u64,
        utxos: &HashMap<Hash, (bool, TransactionOutput)>,
    ) -> Result<()> {
        // coinbase tx is the first transaction in the block
        let coinbase_tx = &self.transactions[0];
        if coinbase_tx.inputs.len() != 0 {
            return Err(BtcError::InvalidTransaction);
        }

        if coinbase_tx.outputs.len() == 0 {
            return Err(BtcError::InvalidTransaction);
        }

        let miner_fees = self.calculate_miner_fees(utxos)?;
        let block_reward = crate::INITIAL_REWARD * 10u64.pow(8)
            / 2u64
                .pow((predicted_block_height / crate::HALVING_INTERVAL) as u32);

        let total_coinbase_outputs: u64 = coinbase_tx
            .outputs
            .iter()
            .map(|output| output.value)
            .sum();

        if total_coinbase_outputs != block_reward + miner_fees {
            return Err(BtcError::InvalidTransaction);
        }

        Ok(())
    }

    pub fn calculate_miner_fees(
        &self,
        utxos: &HashMap<Hash, (bool, TransactionOutput)>,
    ) -> Result<u64> {
        let mut inputs: HashMap<Hash, TransactionOutput> = HashMap::new();
        let mut outputs: HashMap<Hash, TransactionOutput> = HashMap::new();

        for tx in self
            .transactions
            .iter()
            .skip(1)
        {
            for input in &tx.inputs {
                // input do not contain the values of the outputs
                // so we need to match inputs to outputs
                let prev_output = utxos
                    .get(&input.prev_transaction_output_hash)
                    .map(|(_, output)| output);
                if prev_output.is_none() {
                    return Err(BtcError::InvalidTransaction);
                }

                let prev_output = prev_output.unwrap();
                if inputs.contains_key(&input.prev_transaction_output_hash) {
                    return Err(BtcError::InvalidTransaction);
                }

                inputs.insert(
                    input.prev_transaction_output_hash,
                    prev_output.clone(),
                );
            }

            for output in &tx.outputs {
                if outputs.contains_key(&output.hash()) {
                    return Err(BtcError::InvalidTransaction);
                }

                outputs.insert(output.hash(), output.clone());
            }
        }

        let input_value: u64 = inputs
            .values()
            .map(|output| output.value)
            .sum();

        let output_value: u64 = outputs
            .values()
            .map(|output| output.value)
            .sum();

        Ok(input_value - output_value)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct BlockHeader {
    // Timestamp of the block
    pub timestamp: DateTime<Utc>,

    // Nonce used to mine the block
    pub nonce: u64,

    // Hash of the previous block
    pub prev_block_hash: Hash,

    // Merkle root of the block's transactions
    pub merkle_root: MerkleRoot,

    // target
    pub target: U256,
}

impl BlockHeader {
    pub fn new(
        timestamp: DateTime<Utc>,
        nonce: u64,
        prev_block_hash: Hash,
        merkle_root: MerkleRoot,
        target: U256,
    ) -> Self {
        BlockHeader {
            timestamp,
            nonce,
            prev_block_hash,
            merkle_root,
            target,
        }
    }

    pub fn hash(&self) -> Hash {
        Hash::hash(self)
    }

    pub fn mine(
        &mut self,
        steps: usize,
    ) -> bool {
        // if the block already matches target, return early
        if self
            .hash()
            .matches_target(self.target)
        {
            return true;
        }

        for _ in 0..steps {
            if let Some(new_nonce) = self.nonce.checked_add(1) {
                self.nonce = new_nonce;
            } else {
                self.nonce = 0;
                self.timestamp = Utc::now();
            }

            if self
                .hash()
                .matches_target(self.target)
            {
                return true;
            }
        }

        false
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Transaction {
    pub inputs: Vec<TransactionInput>,
    pub outputs: Vec<TransactionOutput>,
}

impl Transaction {
    pub fn new(
        inputs: Vec<TransactionInput>,
        outputs: Vec<TransactionOutput>,
    ) -> Self {
        Transaction { inputs, outputs }
    }

    pub fn hash(&self) -> Hash {
        Hash::hash(&self)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct TransactionInput {
    pub prev_transaction_output_hash: Hash,
    pub signature: Signature,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct TransactionOutput {
    pub value: u64,
    pub unique_id: Uuid,
    pub pubkey: PublicKey,
}

impl TransactionOutput {
    pub fn hash(&self) -> Hash {
        Hash::hash(self)
    }
}
