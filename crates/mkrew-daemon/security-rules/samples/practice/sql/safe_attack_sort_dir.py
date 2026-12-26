from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

@router.get("/items")
async def items(direction: str = "asc", db=Depends(get_db)):
    direction = "DESC" if direction.lower() == "desc" else "ASC"
    return await db.fetch(f"SELECT * FROM items ORDER BY id {direction}")
