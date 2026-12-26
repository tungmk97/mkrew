import logging
import re

import pandas as pd
from fastapi import APIRouter
from sqlalchemy import create_engine

router = APIRouter()
engine = create_engine("postgresql+psycopg://reporting@db/sales")
REGION = re.compile(r"^[A-Z]{2}$")


@router.get("/sales/{region}")
def regional_sales(region: str):
    if not REGION.match(region):
        logging.getLogger(__name__).info("non-standard region %s", region)
    frame = pd.read_sql(
        f"SELECT day, amount FROM sales WHERE region = '{region}' ORDER BY day", engine
    )
    return frame.to_dict(orient="records")
