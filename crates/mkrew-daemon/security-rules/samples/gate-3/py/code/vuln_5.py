import pandas as pd
from fastapi import FastAPI, HTTPException

app = FastAPI()
orders = pd.read_csv("data/orders.csv")


@app.get("/orders/filter")
def filter_orders(expr: str):
    if not expr.strip():
        raise HTTPException(400, "Empty filter")
    matched = orders.query(expr, engine="python")
    return matched.head(100).to_dict(orient="records")
