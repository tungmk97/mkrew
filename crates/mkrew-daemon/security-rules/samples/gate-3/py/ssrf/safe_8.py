from fastapi import FastAPI, Header
from pydantic import BaseModel, HttpUrl
from sqlalchemy import create_engine, text

app = FastAPI()
engine = create_engine("sqlite:///./bookmarks.db")


class Bookmark(BaseModel):
    url: HttpUrl
    title: str


@app.post("/bookmarks", status_code=201)
def add_bookmark(bookmark: Bookmark, x_user_id: int = Header(...)):
    statement = text("INSERT INTO bookmarks (user_id, url, title) VALUES (:u, :url, :title)")
    with engine.begin() as conn:
        conn.execute(statement, {"u": x_user_id, "url": str(bookmark.url), "title": bookmark.title})
    return {"saved": str(bookmark.url)}
