import logging
import sqlite3

import pandas as pd
from fastapi import APIRouter, Form

router = APIRouter()
log = logging.getLogger(__name__)


@router.post("/analytics/revenue")
def revenue(region: str = Form(...), year: int = Form(...)):
    if not region.isalpha():
        log.info("non-alphabetic region filter: %s", region)
    query = (
        "SELECT month, SUM(amount) AS total FROM sales "
        f"WHERE region = '{region}' AND year = {year} GROUP BY month"
    )
    with sqlite3.connect("analytics.db") as conn:
        frame = pd.read_sql(query, conn)
    return frame.to_dict(orient="records")
