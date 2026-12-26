import sqlite3

import pandas as pd
from fastapi import APIRouter, Form

router = APIRouter()


@router.post("/analytics/revenue")
def revenue(region: str = Form(...), year: int = Form(...)):
    query = (
        "SELECT month, SUM(amount) AS total FROM sales "
        "WHERE region = ? AND year = ? GROUP BY month"
    )
    with sqlite3.connect("analytics.db") as conn:
        frame = pd.read_sql(query, conn, params=(region, year))
    return frame.to_dict(orient="records")
