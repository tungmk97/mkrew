from fastapi import APIRouter, Depends, HTTPException
from fastapi.responses import FileResponse
from sqlalchemy import select
from sqlalchemy.ext.asyncio import AsyncSession

from .database import get_async_session
from .models import Invoice

router = APIRouter()


@router.get("/invoices/{invoice_id}/pdf")
async def invoice_pdf(invoice_id: int, db: AsyncSession = Depends(get_async_session)):
    stored_path = await db.scalar(select(Invoice.pdf_path).where(Invoice.id == invoice_id))
    if stored_path is None:
        raise HTTPException(404, "no such invoice")
    return FileResponse(stored_path, media_type="application/pdf")
