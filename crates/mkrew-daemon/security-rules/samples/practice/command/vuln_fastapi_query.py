import subprocess
from fastapi import FastAPI, APIRouter, Depends, Query, UploadFile, Request
from pydantic import BaseModel
app = FastAPI()
@app.get("/ping")
def ping(host: str):
    return subprocess.check_output(f"ping -n 1 {host}", shell=True).decode()
