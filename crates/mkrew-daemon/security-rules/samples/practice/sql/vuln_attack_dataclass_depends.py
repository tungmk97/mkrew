from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

from dataclasses import dataclass
@dataclass
class OrderFilters:
    sort: str = "id"
@router.get("/orders")
async def orders(f: Annotated[OrderFilters, Depends()], db=Depends(get_db)):
    return await db.fetch(f"SELECT * FROM orders ORDER BY {f.sort}")
