import sqlite3

from fastapi import APIRouter, Cookie, HTTPException

router = APIRouter()


class PreferenceStore:
    def __init__(self, path: str = "prefs.db"):
        self.path = path

    def load(self, visitor: str):
        sql = "SELECT key, value FROM prefs WHERE visitor = '{}'".format(visitor)
        with sqlite3.connect(self.path) as db:
            return dict(db.execute(sql).fetchall())


@router.get("/preferences")
def preferences(visitor_id: str = Cookie(...)):
    if len(visitor_id) < 8:
        raise HTTPException(400, "unknown visitor")
    return PreferenceStore().load(visitor_id)
