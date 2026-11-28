# Sylva and Strata

**Sylva** is a desktop browser built with Tauri, Rust, and React featuring an integrated multi-step browser agent, workspace spaces, memory persistence, and study tools. **Strata** is its companion hybrid search engine combining a local SQLite/BM25/PageRank index with live multi-source web retrieval and SafeSearch filtering.

When Sylva launches, it automatically checks `127.0.0.1:8000` and spawns the Strata FastAPI backend in the background if it is not already running, serving both the search API and Strata's production web interface directly inside the browser.

## Repository Structure

```text
sylva-strata/
├── Sylva/                      # Tauri v2 desktop browser and agent runtime
│   ├── src/                    # React + TypeScript browser UI
│   │   ├── components/         # CommandBar, WebviewArea, AgentPanel, OrchestratorPanel, StudyModule, NeuroPanel, Spaces, Memory
│   │   └── ...
│   └── src-tauri/              # Rust backend and Tauri host
│       └── src/
│           ├── bridge/         # CDP driver and reqwest read-only ScraperDriver
│           ├── commands/       # IPC commands (browser, agent, chat, memory, study)
│           ├── core/           # Agent runtime, orchestrator, gate, reflection, prompts
│           ├── db/             # SQLite schema and migrations
│           └── lib.rs          # App setup and automatic Strata backend launcher
└── Strata/                     # Independent hybrid search engine
    ├── src/                    # React + TypeScript + Tailwind search UI
    └── sylvasearch/backend/
        ├── app/
        │   ├── main.py         # FastAPI endpoints and static dist serving
        │   ├── database.py     # SQLite corpus and link storage
        │   ├── url_utils.py    # URL canonicalization and safety validation
        │   ├── crawler/        # Frontier crawler, robots politeness, live WebRetriever
        │   ├── indexer/        # Inverted index and tokenizer
        │   └── search/         # BM25 engine, PageRank, ImageRelevanceScorer, NSFWFilter
        └── tests/              # Pytest unit and integration suite
```

## Key Features

### Sylva Desktop Browser (`Sylva/`)
- **Hybrid Page Driver:** Drives live web pages via Chrome DevTools Protocol (`bridge/cdp.rs`) with a read-only `ScraperDriver` fallback (`bridge/page_driver.rs`) for environments without CDP.
- **Agent Runtime and Orchestrator:** Multi-step task execution with gating, reflection, and action logging (`core/orchestrator.rs`, `core/agent_runtime.rs`).
- **Workspace Modules:** Tabbed webview management, Command Bar, Spaces, Memory persistence, Study Module, and Neuro Panel backed by local SQLite storage (`db/migrations.rs`).
- **Integrated Search:** Automatically starts and connects to Strata on `http://127.0.0.1:8000`.

### Strata Search Engine (`Strata/`)
- **Hybrid Ranking:** Combines local BM25 full-text scoring, PageRank authority, and navigational root-domain boosting with live parallel web retrieval (`WebRetriever`).
- **Category Views:** Supports `All`, `Images` (Bing Images, Wikimedia Commons, Wikipedia PageImages), `Videos` (YouTube), and `News` (Google News RSS), plus live autocomplete suggestions.
- **SafeSearch / NSFW Filtering:** Toggleable `NSFWFilter` (`safe_search=true|false`) blocking explicit adult content, gore, bloodshed, and graphic violence at the query, domain/URL, and result levels alongside upstream SafeSearch parameters.
- **Frontier Crawler:** Robots-aware web crawler with per-host politeness and URL canonicalization.

## Getting Started

### Prerequisites
- Rust toolchain and Cargo (for Tauri)
- Python 3.11+
- Node.js 18+ and npm / pnpm

### 1. Clone the repository

```bash
git clone https://github.com/codesbyashmit/sylva-strata.git
cd sylva-strata
```

### 2. Build the Strata frontend and run the backend

```powershell
cd Strata
npm install
npm run build

cd sylvasearch\backend
python -m uvicorn app.main:app --host 127.0.0.1 --port 8000
```

Interactive API documentation is available at `http://127.0.0.1:8000/docs`.

### 3. Run or build Sylva

From `Sylva/`:

```powershell
npm install
npm run tauri dev
```

To build the standalone desktop executable:

```powershell
npm run tauri build
```

## Testing

**Sylva (Rust):**

```powershell
cd Sylva\src-tauri
cargo check
cargo test
```

**Strata (Python + Frontend):**

```powershell
cd Strata\sylvasearch\backend
python -m pytest tests/ -v
```

```powershell
cd Strata
npm run lint
npm run build
```
