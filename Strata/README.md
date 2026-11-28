# Strata

Strata is a hybrid search engine combining a local SQLite/BM25 inverted index and PageRank authority model with live multi-source web retrieval, built on a FastAPI backend and a React + TypeScript frontend.

## Capabilities

### Search and Ranking
- **BM25 + PageRank Scoring:** Full-text inverted index (`app/indexer/index.py`) paired with BM25 relevance, PageRank authority (`app/search/pagerank.py`), and navigational root-domain boosting (`app/search/engine.py`).
- **Hybrid Retrieval:** Merges live results from `WebRetriever` (`app/crawler/web_retriever.py`) with local indexed documents across `All`, `Images`, `Videos`, and `News` categories.
- **Image Relevance Scoring:** Aggregates Bing Images, Wikimedia Commons, and Wikipedia PageImages, filtered and ranked through `ImageRelevanceScorer` (`app/search/image_scorer.py`).
- **SafeSearch / NSFW Filtering:** Multi-layer `NSFWFilter` (`app/search/nsfw_filter.py`) toggled from the UI (`SafeSearch: ON/OFF`) that blocks explicit adult content, gore, bloodshed, and graphic violence at the query, domain/URL, and result-text levels while passing upstream SafeSearch parameters.

### Crawling and Storage
- **Frontier Crawler:** Robots-aware web crawler (`app/crawler/crawler.py`, `app/crawler/politeness.py`) with URL canonicalization and safety checks (`app/url_utils.py`).
- **SQLite Persistence:** Stores documents, links, frontier state, and PageRank scores in `sylvasearch/backend/data/sylvasearch.db` (`app/database.py`).

### Web Interface
- **React + Vite + Tailwind CSS (`src/`):** Landing page and results workspace with category tabs (`All`, `Images`, `Videos`, `News`), live autocomplete suggestions, image grid, video list, knowledge panel, crawler modal, dark/light theme toggle, and persistent SafeSearch toggle.
- **Production Serving:** FastAPI serves the built frontend bundle from `dist/` directly on `http://127.0.0.1:8000`.

## Project Structure

```text
Strata/
├── src/                        # React + TypeScript frontend
│   ├── components/             # UI components (Header, LandingPage, ImageResultGrid, etc.)
│   ├── services/api.ts         # Backend API client
│   └── App.tsx                 # Main application state and routing
├── sylvasearch/backend/
│   ├── app/
│   │   ├── main.py             # FastAPI app and static dist serving
│   │   ├── database.py         # SQLite schema and connection helpers
│   │   ├── url_utils.py        # URL canonicalization and validation
│   │   ├── crawler/            # Frontier crawler, politeness, live WebRetriever
│   │   ├── indexer/            # Inverted index and tokenizer
│   │   └── search/             # BM25 engine, PageRank, image scorer, NSFW filter
│   ├── data/                   # SQLite corpus and evaluation datasets
│   ├── scripts/                # Ranking benchmarks and evaluation scripts
│   └── tests/                  # Pytest unit and integration suite
├── start.bat                   # Windows launcher for backend + frontend
├── package.json
└── vite.config.ts
```

## Getting Started

### Prerequisites
- Python 3.11+
- Node.js 18+ and npm

### 1. Clone the repository

```bash
git clone https://github.com/codesbyashmit/sylva-strata.git
cd sylva-strata
```

### 2. Run the backend

```powershell
cd sylvasearch\backend
python -m uvicorn app.main:app --host 127.0.0.1 --port 8000 --reload
```

Interactive API documentation is available at `http://127.0.0.1:8000/docs`.

### 3. Run or build the frontend

From the repository root:

```powershell
npm install
npm run dev
```

For production (served automatically by FastAPI from `dist/`):

```powershell
npm run build
```

On Windows, `start.bat` launches both the backend and Vite dev server together.

## API Endpoints

| Method | Endpoint | Description |
|---|---|---|
| `GET` | `/health` | Service status and indexed document count |
| `GET` | `/search` | Paginated search (`q`, `category`, `page`, `limit`, `safe_search`) |
| `GET` | `/suggest` | Autocomplete query suggestions (`q`, `safe_search`) |
| `GET` | `/pagerank` | Top ranked URLs by PageRank score |
| `GET` | `/graph` | Link graph metadata |

Example request:

```python
import requests

res = requests.get(
    "http://127.0.0.1:8000/search",
    params={"q": "python tutorial", "category": "all", "safe_search": True},
    timeout=10,
)
res.raise_for_status()
print(res.json()["results"])
```

## Testing

Run the backend test suite from `sylvasearch/backend`:

```powershell
python -m pytest tests/ -v
```

Run frontend linting and typecheck/build from the repository root:

```powershell
npm run lint
npm run build
```
