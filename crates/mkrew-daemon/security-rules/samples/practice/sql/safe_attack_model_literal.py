from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

class Page(BaseModel):
    order: Literal["asc", "desc"] = "asc"
    limit: int = 20
@router.post("/list")
async def listing(p: Page, db=Depends(get_db)):
    return await db.fetch(f"SELECT * FROM t ORDER BY id {p.order} LIMIT {p.limit}")
