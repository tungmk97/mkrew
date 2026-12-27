import pandas as pd
from fastapi import APIRouter, HTTPException
from sqlalchemy import create_engine, text

router = APIRouter()
engine = create_engine("postgresql+psycopg://reporting@db/sales")


@router.get("/revenue")
def revenue(region: str, year: int):
    query = text(
        "SELECT month, SUM(amount) AS total FROM sales "
        "WHERE region = :region AND year = :year GROUP BY month"
    )
    frame = pd.read_sql(query, engine, params={"region": region, "year": year})
    if frame.empty:
        raise HTTPException(404, "no data")
    return frame.to_dict(orient="records")
