from fastapi import FastAPI, HTTPException
from sqlalchemy import Column, Integer, String, create_engine, select, text
from sqlalchemy.orm import Session, declarative_base

app = FastAPI()
Base = declarative_base()
engine = create_engine("sqlite:///./blog.db")


class Post(Base):
    __tablename__ = "posts"
    id = Column(Integer, primary_key=True)
    author = Column(String)
    title = Column(String)


@app.get("/posts")
def posts(author: str, tag: str):
    if not author.isalnum():
        raise HTTPException(400, "Invalid author")
    stmt = select(Post).where(Post.author == author).where(text(f"posts.title LIKE '%#{tag}%'"))
    with Session(engine) as session:
        found = session.scalars(stmt).all()
        return [{"id": p.id, "title": p.title} for p in found]
