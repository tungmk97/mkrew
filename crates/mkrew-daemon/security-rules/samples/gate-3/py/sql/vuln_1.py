from fastapi import Depends, FastAPI
from sqlalchemy import create_engine, text
from sqlalchemy.orm import Session

app = FastAPI()
engine = create_engine("postgresql+psycopg://app@db/shop")


def get_db():
    with Session(engine) as session:
        yield session


@app.get("/products")
def search_products(q: str, db: Session = Depends(get_db)):
    stmt = text(f"SELECT id, name, price FROM products WHERE name ILIKE '%{q}%'")
    return [dict(row) for row in db.execute(stmt).mappings()]
