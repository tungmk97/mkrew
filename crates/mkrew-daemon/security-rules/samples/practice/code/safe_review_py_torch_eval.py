import torch
from fastapi import APIRouter
from pydantic import BaseModel
from app.ml import load_model
router = APIRouter()
model = load_model()

class Features(BaseModel):
    text: str

@router.post("/predict")
def predict(features: Features):
    model.eval()
    with torch.no_grad():
        return {"score": float(model(features.text))}
