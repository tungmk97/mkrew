import asyncpg
from fastapi import FastAPI
from pydantic import BaseModel

app = FastAPI()


class Snippet(BaseModel):
    title: str
    language: str
    source: str


@app.post("/snippets", status_code=201)
async def store_snippet(snippet: Snippet):
    conn = await asyncpg.connect("postgresql://app@db/gists")
    try:
        snippet_id = await conn.fetchval(
            "INSERT INTO snippets (title, language, source) VALUES ($1, $2, $3) RETURNING id",
            snippet.title, snippet.language, snippet.source,
        )
    finally:
        await conn.close()
    return {"id": snippet_id}
