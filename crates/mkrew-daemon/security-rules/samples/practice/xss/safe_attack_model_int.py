from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

class Item(BaseModel):
    qty: int
    price: float
@router.post("/sum", response_class=HTMLResponse)
def s(item: Item):
    return f"<b>{item.qty * item.price}</b>"
