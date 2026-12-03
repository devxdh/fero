use super::{
    Block,
    Transaction,
    TransactionOutput,
};
use crate::U256;
use crate::error::{
    BtcError,
    Result,
};
use crate::sha256::Hash;
use crate::util::MerkleRoot;
use crate::util::Saveable;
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
use std::io::{
    Error as IoError,
    ErrorKind as IoErrorKind,
    Read,
    Result as IoResult,
    Write,
};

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

    pub fn calculate_block_reward(&self) -> u64 {
        let block_height = self.block_height();
        let halvings = block_height / crate::HALVING_INTERVAL;
        (crate::INITIAL_REWARD * 10u64.pow(8)) >> halvings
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

impl Saveable for Blockchain {
    fn load<I: Read>(reader: I) -> IoResult<Self> {
        ciborium::de::from_reader(reader).map_err(|_| {
            IoError::new(
                IoErrorKind::InvalidData,
                "Failed to deserialize Blockchain",
            )
        })
    }

    fn save<O: Write>(
        &self,
        writer: O,
    ) -> IoResult<()> {
        ciborium::ser::into_writer(self, writer).map_err(|_| {
            IoError::new(
                IoErrorKind::InvalidData,
                "Failed to serialize Blockchain",
            )
        })
    }
}
