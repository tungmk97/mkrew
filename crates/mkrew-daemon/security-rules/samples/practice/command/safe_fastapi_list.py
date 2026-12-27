import subprocess
from fastapi import FastAPI, APIRouter, Depends, Query, UploadFile, Request
from pydantic import BaseModel
app = FastAPI()
@app.get("/ping")
def ping(count: int):
    return subprocess.run(["ping", "-n", str(count), "localhost"], capture_output=True).stdout.decode()
