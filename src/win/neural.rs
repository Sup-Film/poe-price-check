//! รันโมเดล ONNX ด้วยตัวรันที่มากับ Windows (Windows ML) บน CPU.

use windows::AI::MachineLearning::{
    LearningModel, LearningModelBinding, LearningModelDevice, LearningModelDeviceKind, LearningModelSession,
    TensorFloat,
};
use windows::Storage::Streams::RandomAccessStreamReference;
use windows::core::{HSTRING, Interface, Result};

use crate::text_reader::Tensor;
use crate::win::imaging::memory_stream;

/// โมเดลที่รับและคืนข้อมูลอย่างละก้อน.
pub struct Network {
    session: LearningModelSession,
    input: HSTRING,
    output: HSTRING,
}

impl Network {
    pub fn open(model: &[u8]) -> Result<Self> {
        let stream = RandomAccessStreamReference::CreateFromStream(&memory_stream(model)?)?;
        let model = LearningModel::LoadFromStream(&stream)?;
        let input = model.InputFeatures()?.GetAt(0)?.Name()?;
        let output = model.OutputFeatures()?.GetAt(0)?.Name()?;
        let device = LearningModelDevice::Create(LearningModelDeviceKind::Cpu)?;
        let session = LearningModelSession::CreateFromModelOnDevice(&model, &device)?;
        Ok(Network { session, input, output })
    }

    pub fn run(&self, input: &Tensor) -> Result<Tensor> {
        let shape: Vec<i64> = input.shape.iter().map(|&length| length as i64).collect();
        let binding = LearningModelBinding::CreateFromSession(&self.session)?;
        binding.Bind(&self.input, &TensorFloat::CreateFromShapeArrayAndDataArray(&shape, &input.values)?)?;
        let result = self.session.Evaluate(&binding, &HSTRING::new())?;
        let output: TensorFloat = result.Outputs()?.Lookup(&self.output)?.cast()?;
        let shape: Vec<usize> = output.Shape()?.into_iter().map(|length| length as usize).collect();
        let mut values = vec![0.0; shape.iter().product()];
        output.GetAsVectorView()?.GetMany(0, &mut values)?;
        Ok(Tensor { shape, values })
    }
}
