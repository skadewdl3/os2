#![no_std]
#![no_main]

#[macro_use]
extern crate alloc;
use alloc::vec::Vec;
use embedded_text::{
    TextBox,
    alignment::HorizontalAlignment,
    style::{HeightMode, TextBoxStyleBuilder},
};

use core::fmt::Write;
use core::time::Duration;
use embedded_graphics::{
    mono_font::{MonoTextStyle, ascii::FONT_6X10},
    pixelcolor::{Gray8, GrayColor, Rgb888},
    prelude::*,
    primitives::{Circle, PrimitiveStyle, Rectangle},
    text::Text,
};
use log::info;
use uefi::{
    Identify, Result,
    boot::{OpenProtocolAttributes, OpenProtocolParams, SearchType, locate_handle_buffer},
    prelude::*,
    proto::{
        console::{
            gop::{BltOp, BltPixel, BltRegion, GraphicsOutput},
            serial::Serial,
        },
        device_path::text::{self, AllowShortcuts, DevicePathToText, DisplayOnly},
        loaded_image::LoadedImage,
    },
};

#[entry]
fn main() -> Status {
    uefi::helpers::init().unwrap();
    init_serial_console();
    info!("Hello world!");
    let gop_handle = match boot::get_handle_for_protocol::<GraphicsOutput>() {
        Ok(h) => {
            info!("Found gop handle");
            h
        }
        _ => {
            info!("Fuck");
            panic!()
        }
    };
    match boot::open_protocol_exclusive::<GraphicsOutput>(gop_handle) {
        Ok(p) => info!("Opened gop"),
        _ => {
            info!("Fuck");
            panic!()
        }
    }

    show_boot_logo().unwrap();
    boot::stall(Duration::from_secs(10));
    Status::SUCCESS
}

fn print_image_details() -> Result {
    // Get handle to bootloader image
    let handle = boot::image_handle();
    let loaded_image = boot::open_protocol_exclusive::<LoadedImage>(handle)?;
    let device_path_to_text_handle =
        *locate_handle_buffer(SearchType::ByProtocol(&DevicePathToText::GUID))?
            .first()
            .expect("DevicePathToText is missing");

    let device_path_to_text =
        boot::open_protocol_exclusive::<DevicePathToText>(device_path_to_text_handle)?;

    let image_device_path = loaded_image.file_path().expect("File path is not set");
    let image_device_path_text = device_path_to_text
        .convert_device_path_to_text(image_device_path, DisplayOnly(true), AllowShortcuts(false))
        .expect("convert_device_path_to_text failed");

    info!("Image path: {}", &*image_device_path_text);

    Ok(())
}

struct Buffer {
    width: usize,
    height: usize,
    buffer: Vec<BltPixel>,
}

impl DrawTarget for Buffer {
    type Color = Rgb888;

    type Error = core::convert::Infallible;

    fn draw_iter<I>(&mut self, pixels: I) -> core::result::Result<(), Self::Error>
    where
        I: IntoIterator<Item = Pixel<Self::Color>>,
    {
        let xspan = 0..=self.width as u32;
        let yspan = 0..=self.height as u32;
        for Pixel(coord, color) in pixels.into_iter() {
            if let Ok((x, y)) = coord.try_into() {
                if !xspan.contains(&x) || !yspan.contains(&y) {
                    continue;
                }
                let pixel = self
                    .pixel(x as usize, y as usize)
                    .expect(&format!("No pixel at these coordinates ({}, {})", x, y));
                pixel.red = color.r();
                pixel.green = color.g();
                pixel.blue = color.b();
            }
        }
        Ok(())
    }
}

impl OriginDimensions for Buffer {
    fn size(&self) -> Size {
        Size::new(self.width as u32, self.height as u32)
    }
}

impl Buffer {
    pub fn new(width: usize, height: usize) -> Self {
        Buffer {
            width,
            height,
            buffer: vec![BltPixel::new(0, 0, 0); width * height],
        }
    }

    pub fn blit(&mut self, gop: &mut GraphicsOutput) -> Result {
        gop.blt(BltOp::BufferToVideo {
            buffer: &self.buffer,
            src: BltRegion::Full,
            dest: (0, 0),
            dims: (self.width, self.height),
        })
    }

    pub fn pixel(&mut self, x: usize, y: usize) -> Option<&mut BltPixel> {
        self.buffer.get_mut(y * self.width + x)
    }
    pub fn blit_pixel(&self, x: usize, y: usize, gop: &mut GraphicsOutput) -> Result {
        let coords = (x, y);
        gop.blt(BltOp::BufferToVideo {
            buffer: &self.buffer,
            src: BltRegion::SubRectangle {
                coords,
                px_stride: self.width,
            },
            dest: coords,
            dims: (1, 1),
        })
    }
}

fn init_serial_console() -> Result {
    let serial_handle = boot::get_handle_for_protocol::<Serial>()?;
    let mut serial = unsafe {
        boot::open_protocol::<Serial>(
            OpenProtocolParams {
                handle: serial_handle,
                agent: boot::image_handle(),
                controller: None,
            },
            OpenProtocolAttributes::GetProtocol,
        )
    }?;
    Ok(())
}

fn show_boot_logo() -> Result {
    let gop_handle = boot::get_handle_for_protocol::<GraphicsOutput>()?;
    let mut gop = boot::open_protocol_exclusive::<GraphicsOutput>(gop_handle)?;

    let (width, height) = gop.current_mode_info().resolution();
    let mut buffer = Buffer::new(width, height);
    info!("display size: {}", buffer.bounding_box().size);

    // Create a new character style
    let style = MonoTextStyle::new(&FONT_6X10, Rgb888::WHITE);

    let textbox_style = TextBoxStyleBuilder::new()
        .height_mode(HeightMode::FitToText)
        .alignment(HorizontalAlignment::Justified)
        .paragraph_spacing(6)
        .build();

    let bounds = Rectangle::new(Point::zero(), buffer.size());

    // Create a text at position (20, 30) and draw it using the previously defined style
    let mut long = "E\n".repeat(100);
    long.push_str("HELLO WORLD");

    let text_box = TextBox::with_textbox_style(&long, bounds, style, textbox_style);

    info!("textbox size: {}", text_box.bounding_box().size);

    let buffer_height = buffer.size().height;
    let textbox_height = text_box.bounding_box().size.height;
    let final_text_box = if textbox_height < buffer_height {
        text_box
    } else {
        let dy = (buffer_height as i32) - (textbox_height as i32);
        info!("dy: {}", dy);
        let new_bounds = Rectangle::new(Point::zero() + Point::new(0, dy), buffer.size());
        TextBox::with_textbox_style(&long, new_bounds, style, textbox_style)
    };

    final_text_box.draw(&mut buffer);

    buffer.blit(&mut gop)?;

    Ok(())
}
