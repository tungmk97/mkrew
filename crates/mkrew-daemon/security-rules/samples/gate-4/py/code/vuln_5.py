import pandas as pd
from fastapi import APIRouter, HTTPException

router = APIRouter()
orders = pd.read_parquet("/data/orders.parquet")


@router.get("/orders/query")
def query_orders(where: str, limit: int = 100):
    if len(where) > 500:
        raise HTTPException(414, "filter too long")
    matched = orders.query(where, engine="python")
    return matched.head(limit).to_dict(orient="records")
