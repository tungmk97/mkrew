from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

@router.get("/multi")
async def multi(q: str, db=Depends(get_db)):
    clause = " OR ".join([f"name LIKE '%{q}%'" for _ in range(2)])
    return await db.fetch(f"SELECT * FROM t WHERE {clause}")
