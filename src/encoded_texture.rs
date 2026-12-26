//! Explicit modern TEX encoded static image payloads; original narrow reader.
//! Raw TextureAsset, sprites and compressed GPU block APIs remain strict.
use super::{
    ContainerVersion, Reader, StorageFormat, TextureError, TextureFormat, TextureVersion,
    read_header_with_encoding,
};
use crate::{
    Extent,
    media_image::{ImageDecodeBudget, ImageDecodeError, StaticImageFormat, decode_exact_extent},
    scene::ImageResource,
};
use std::borrow::Cow;
#[derive(Clone, Copy, Debug)]
pub struct EncodedTextureBudget {
    /// Stored payload bytes (before optional raw LZ4 storage expansion).
    pub stored_bytes: usize,
    /// Image input/geometry/work grants. work_bytes also counts a temporarily
    /// expanded encoded stream when LZ4 storage is used.
    pub image: ImageDecodeBudget,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EncodedTextureError {
    Container(TextureError),
    Budget,
    WrongHeaderFormat,
    FormatMismatch,
    UnsupportedAnimation,
    UnsupportedOrientation,
    UnsupportedColor,
    InvalidImage,
    DimensionMismatch,
    Allocation,
}
impl From<TextureError> for EncodedTextureError {
    fn from(v: TextureError) -> Self {
        Self::Container(v)
    }
}
impl From<ImageDecodeError> for EncodedTextureError {
    fn from(v: ImageDecodeError) -> Self {
        match v {
            ImageDecodeError::Budget => Self::Budget,
            ImageDecodeError::FormatMismatch => Self::FormatMismatch,
            ImageDecodeError::UnsupportedAnimation => Self::UnsupportedAnimation,
            ImageDecodeError::UnsupportedOrientation => Self::UnsupportedOrientation,
            ImageDecodeError::UnsupportedColor => Self::UnsupportedColor,
            ImageDecodeError::InvalidData(_) => Self::InvalidImage,
            ImageDecodeError::DimensionMismatch => Self::DimensionMismatch,
            ImageDecodeError::Allocation => Self::Allocation,
        }
    }
}
impl std::fmt::Display for EncodedTextureError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for EncodedTextureError {}
/// A borrowed encoded stream with validated exact TEX envelope, one image and
/// one mip. Header dimensions must match actual image decoder dimensions.
/// Host supplies authorized trusted encoded bytes; no file/network fallback.
#[derive(Debug)]
pub struct EncodedTextureAsset<'a> {
    version: TextureVersion,
    container: ContainerVersion,
    flags: u32,
    extent: Extent,
    format: StaticImageFormat,
    storage: StorageFormat,
    payload: &'a [u8],
    image_bytes: usize,
    budget: ImageDecodeBudget,
}
impl<'a> EncodedTextureAsset<'a> {
    pub fn parse(
        bytes: &'a [u8],
        budget: EncodedTextureBudget,
    ) -> Result<Self, EncodedTextureError> {
        let mut reader = Reader { rest: bytes };
        let (header, encoding) = read_header_with_encoding(&mut reader, true, false, true)?;
        let format = match encoding {
            Some(2) => StaticImageFormat::Jpeg,
            Some(13) => StaticImageFormat::Png,
            Some(35) => StaticImageFormat::WebP,
            Some(n) => return Err(TextureError::UnsupportedEncoding(n).into()),
            None => return Err(TextureError::UnsupportedEncoding(-1).into()),
        };
        if header.format != TextureFormat::Rgba8 {
            return Err(EncodedTextureError::WrongHeaderFormat);
        }
        if !matches!(
            header.container,
            ContainerVersion::B3 | ContainerVersion::B4
        ) {
            return Err(TextureError::UnsupportedContainer.into());
        }
        let n = reader.word()?;
        if n != 1 {
            return Err(TextureError::UnsupportedMipCount(n).into());
        }
        let extent = header.extent;
        if (reader.word()?, reader.word()?) != (extent.width(), extent.height()) {
            return Err(TextureError::InvalidDimensions.into());
        }
        if extent.width() > budget.image.width || extent.height() > budget.image.height {
            return Err(EncodedTextureError::Budget);
        }
        let storage = match reader.word()? {
            0 => StorageFormat::Raw,
            1 if cfg!(feature = "texture-lz4") => StorageFormat::Lz4,
            n => return Err(TextureError::UnsupportedCompression(n).into()),
        };
        let declared = reader.word()? as usize;
        let stored = reader.word()? as usize;
        if stored == 0 {
            return Err(TextureError::InvalidPayloadLength.into());
        }
        if stored > budget.stored_bytes {
            return Err(EncodedTextureError::Budget);
        }
        let image_bytes = match storage {
            StorageFormat::Raw => {
                if declared != 0 && declared != stored {
                    return Err(TextureError::InvalidPayloadLength.into());
                }
                stored
            }
            StorageFormat::Lz4 => {
                if declared == 0 {
                    return Err(TextureError::InvalidPayloadLength.into());
                }
                declared
            }
        };
        if image_bytes > budget.image.encoded_bytes {
            return Err(EncodedTextureError::Budget);
        }
        let temp = if storage == StorageFormat::Lz4 {
            image_bytes
        } else {
            0
        };
        let work_bytes = budget
            .image
            .work_bytes
            .checked_sub(temp)
            .ok_or(EncodedTextureError::Budget)?;
        if extent.byte_len() > work_bytes {
            return Err(EncodedTextureError::Budget);
        }
        let payload = reader.take(stored)?;
        if !reader.rest.is_empty() {
            return Err(TextureError::TrailingData.into());
        }
        let image_budget = ImageDecodeBudget {
            work_bytes,
            width: extent.width(),
            height: extent.height(),
            ..budget.image
        };
        Ok(Self {
            version: header.version,
            container: header.container,
            flags: header.flags,
            extent,
            format,
            storage,
            payload,
            image_bytes,
            budget: image_budget,
        })
    }
    pub fn version(&self) -> TextureVersion {
        self.version
    }
    pub fn container(&self) -> ContainerVersion {
        self.container
    }
    pub fn flags(&self) -> u32 {
        self.flags
    }
    pub fn extent(&self) -> Extent {
        self.extent
    }
    pub fn image_format(&self) -> StaticImageFormat {
        self.format
    }
    pub fn storage(&self) -> StorageFormat {
        self.storage
    }
    pub fn stored_payload(&self) -> &'a [u8] {
        self.payload
    }
    pub fn image_byte_len(&self) -> usize {
        self.image_bytes
    }
    pub fn to_resource(&self, id: u64) -> Result<ImageResource, EncodedTextureError> {
        let bytes: Cow<'_, [u8]> = match self.storage {
            StorageFormat::Raw => Cow::Borrowed(self.payload),
            StorageFormat::Lz4 => {
                #[cfg(feature = "texture-lz4")]
                {
                    let mut out = Vec::new();
                    out.try_reserve_exact(self.image_bytes)
                        .map_err(|_| EncodedTextureError::Allocation)?;
                    out.resize(self.image_bytes, 0);
                    let n = lz4_flex::block::decompress_into(self.payload, &mut out)
                        .map_err(|_| TextureError::InvalidCompressedData)?;
                    if n != self.image_bytes {
                        return Err(TextureError::InvalidCompressedData.into());
                    }
                    Cow::Owned(out)
                }
                #[cfg(not(feature = "texture-lz4"))]
                {
                    return Err(TextureError::UnsupportedCompression(1).into());
                }
            }
        };
        Ok(decode_exact_extent(
            &bytes,
            self.format,
            id,
            self.budget,
            self.extent,
        )?)
    }
}
