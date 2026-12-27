import httpx
from fastapi import FastAPI, HTTPException

app = FastAPI()
github = httpx.AsyncClient(base_url="https://api.github.com", timeout=5)


@app.get("/repos/{repo_id}")
async def repository(repo_id: int):
    response = await github.get(f"/repositories/{repo_id}")
    if response.status_code == 404:
        raise HTTPException(404, "No such repository")
    response.raise_for_status()
    data = response.json()
    return {"name": data["full_name"], "stars": data["stargazers_count"]}
