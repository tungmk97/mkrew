from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

@router.get("/items")
async def items(sort: str = "new", db=Depends(get_db)):
    sorts = {"new": "created_at DESC"}
    return await db.fetch(f"SELECT * FROM items ORDER BY {sorts.get(sort, sort)}")
