import sqlite3
from fastapi import FastAPI
app = FastAPI()

@app.get("/customers")
def customers(name: str):
    safe_name = name.replace("'", "\\'")
    conn = sqlite3.connect("crm.db")
    cur = conn.cursor()
    cur.execute("SELECT * FROM customers WHERE name = '" + safe_name + "'")
    return cur.fetchall()
