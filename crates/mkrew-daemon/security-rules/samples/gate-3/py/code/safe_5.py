import pandas as pd
from fastapi import FastAPI, HTTPException

app = FastAPI()
orders = pd.read_csv("data/orders.csv")
FILTERABLE = {"status", "country", "channel"}


@app.get("/orders/filter")
def filter_orders(column: str, value: str):
    if column not in FILTERABLE:
        raise HTTPException(400, "Column is not filterable")
    matched = orders[orders[column] == value]
    return matched.head(100).fillna("").to_dict(orient="records")
