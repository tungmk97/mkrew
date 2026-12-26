from fastapi import APIRouter, Depends, HTTPException, Query, Request, UploadFile, Path as PathParam, WebSocket
from fastapi.responses import FileResponse, HTMLResponse, RedirectResponse, Response, PlainTextResponse
from pydantic import BaseModel, Field, field_validator
from typing import Annotated, Literal
from pathlib import Path
import os, re, subprocess, asyncio, shlex, httpx
router = APIRouter()

@router.get("/p")
async def p(city: str, conn=Depends(get_conn)):
    stmt = await conn.prepare(f"SELECT * FROM shops WHERE city = '{city}'")
    return await stmt.fetch()
