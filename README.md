# Fero

A minimal Bitcoin-like blockchain built from scratch in Rust — featuring a P2P node, a CPU miner, an interactive CLI wallet, and a shared cryptography/consensus library.

> Built as an educational from-scratch implementation inspired by *Building Bitcoin in Rust* by Lukáš Hozda.

## Workspace Structure

- **`lib/`** — Core primitives: `Blockchain`, `Block`, `Transaction` (UTXO model), SHA-256 hashing, `secp256k1` keys & signatures, Merkle trees, CBOR TCP wire protocol (`Message`), and key/block CLI tools (`key_gen`, `block_gen`, etc.).
- **`node/`** — Async P2P node (`tokio` + `dashmap`) that validates blocks/transactions, manages the mempool, persists the chain to disk, and serves miners and wallets.
- **`miner/`** — Connects to a node over TCP, fetches/validates block templates every 5s, mines on a dedicated OS thread (`flume` channel), and submits solved blocks.
- **`wallet/`** — Colored interactive CLI wallet that syncs UTXOs from a node, tracks your balance, and signs/submits transactions.

## Features

- **UTXO Model & `secp256k1` Signatures:** No account balances — spends consume unspent outputs, verify ECDSA signatures, and create change outputs.
- **Proof-of-Work & Difficulty Adjustment:** SHA-256 target matching (`10s` ideal block time, difficulty retargeting every `50` blocks, halving every `210` blocks starting at `50 BTC`).
- **Mempool Management:** Fee-sorted transaction pool with automatic expiry (`600s`) and double-spend checks.
- **Binary Wire Protocol:** Length-prefixed CBOR (`ciborium`) framing over async TCP.
- **Isolated Runtime Data:** Keys, configs, blockchain snapshots, and logs are stored in `data/` (git-ignored).

---

## Quick Start

### 1. Generate Keypairs

```bash
cargo run --bin key_gen alice
cargo run --bin key_gen bob
```

Creates `data/alice.pub.pem`, `data/alice.priv.cbor`, `data/bob.pub.pem`, and `data/bob.priv.cbor`.

### 2. Start a Seed Node (Terminal 1)

```bash
cargo run --bin node
```

Listens on `0.0.0.0:9000`, saves `./data/blockchain.cbor` every 15s, and cleans expired mempool transactions every 30s.

### 3. Start the Miner (Terminal 2)

```bash
cargo run --bin miner -- -a 127.0.0.1:9000 -p ./data/alice.pub.pem
```

Mines blocks and sends the `50 BTC` block reward (+ fees) to Alice's public key.

### 4. Configure and Run the Wallet (Terminal 3)

Generate `data/wallet_config.toml` (pre-configured with Alice's keys and Alice/Bob contacts):

```bash
cargo run --bin wallet -- generate-config
```

Start the wallet:

```bash
cargo run --bin wallet
```

**Wallet commands:**
- `balance` (`b`) — refresh UTXOs and display balance in BTC and satoshis
- `send` (`s`) — interactive prompt, or one-line: `send Bob 10` (BTC) / `send Bob 50000 sats`
- `contacts` (`c`) — list configured contacts
- `keys` (`k`) — list configured key files
- `refresh` (`r`) — sync UTXOs from the node
- `help` (`h`) — show commands
- `quit` (`q`) — exit

### (Optional) Sync a Second Node

```bash
cargo run --bin node -- --port 9001 --blockchain-file ./data/blockchain2.cbor 127.0.0.1:9000
```

Connects to `127.0.0.1:9000`, discovers peers, downloads the longest chain, rebuilds UTXOs, and listens on `0.0.0.0:9001`.

---

## Simplifications vs. Real Bitcoin

- **Signatures:** Uses direct `secp256k1` verification on output hashes rather than Bitcoin Script.
- **Wire Format:** Uses length-prefixed CBOR (`ciborium`) instead of Bitcoin's custom binary protocol.
- **Consensus:** Syncs from the peer with the highest block count on startup; does not implement fork reorganization (reorgs).
- **Gossip:** Broadcasts new blocks/transactions one hop to directly connected peers.
