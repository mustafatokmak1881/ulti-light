#![no_std]
#![no_main]

use esp_backtrace as _;
use esp_println::println;
use esp_hal::{
    delay::Delay,
    main,
    rmt::Rmt,
    time::Rate,
};

use esp_hal_smartled::{smart_led_buffer, SmartLedsAdapter};
use smart_leds::{brightness, RGB8, SmartLedsWrite};

esp_bootloader_esp_idf::esp_app_desc!();

const LED_COUNT: usize = 12;
// USB hattını zorlamamak için global parlaklık sınırı.
// 12 LED tam beyazda bile yaklaşık 90mA civarı LED akımı hedeflenir.
const USB_SAFE_MAX_BRIGHTNESS: u8 = 32;

#[inline]
fn usb_safe(level: u8) -> u8 {
    ((level as u16 * USB_SAFE_MAX_BRIGHTNESS as u16) / 255) as u8
}

#[main]
fn main() -> ! {
    let peripherals = esp_hal::init(esp_hal::Config::default());
    let delay = Delay::new();

    println!("HASAGI! Yasuo Ulti Efekti Basliyor...");

    let rmt = Rmt::new(peripherals.RMT, Rate::from_mhz(80)).unwrap();
    let mut rmt_buffer = smart_led_buffer!(LED_COUNT);
    let mut led = SmartLedsAdapter::new(rmt.channel0, peripherals.GPIO8, &mut rmt_buffer);

    // Renk Tanımları
    let ruzgar_mavi = RGB8::new(0, 255, 200);   // Turkuaz rüzgar rengi
    let celik_beyaz = RGB8::new(255, 255, 255); // Parlak vuruş anı
    let kapali = RGB8::new(0, 0, 0);
    let mut frame = [kapali; LED_COUNT];

    loop {
        // 1. HAZIRLIK: Rüzgar efekti (12 LED üzerinde dolaşan turkuaz dalga)
        println!("Sorye! (Havaya savurma)");
        for _ in 0..2 {
            for head in 0..LED_COUNT {
                for px in &mut frame {
                    *px = kapali;
                }
                frame[head] = ruzgar_mavi;
                frame[(head + LED_COUNT - 1) % LED_COUNT] = RGB8::new(0, 120, 90);
                frame[(head + LED_COUNT - 2) % LED_COUNT] = RGB8::new(0, 60, 45);

                led.write(brightness(frame.iter().cloned(), usb_safe(90))).unwrap();
                delay.delay_millis(35);
            }
        }

        // 2. ULTI ANI: "SON NEFES!" (Halka şeklinde hızlı beyaz-turkuaz çakmalar)
        println!("TON!");
        for _ in 0..3 {
            for px in &mut frame {
                *px = celik_beyaz;
            }
            led.write(brightness(frame.iter().cloned(), usb_safe(255))).unwrap();
            delay.delay_millis(50);

            for (idx, px) in frame.iter_mut().enumerate() {
                *px = if idx % 2 == 0 { ruzgar_mavi } else { kapali };
            }
            led.write(brightness(frame.iter().cloned(), usb_safe(140))).unwrap();
            delay.delay_millis(50);
        }

        // 3. VURUŞ: Merkezden dışa yayılan beyaz patlama
        for radius in 0..(LED_COUNT / 2 + 1) {
            for px in &mut frame {
                *px = kapali;
            }
            let left = (LED_COUNT / 2 + LED_COUNT - radius) % LED_COUNT;
            let right = (LED_COUNT / 2 + radius) % LED_COUNT;
            frame[left] = celik_beyaz;
            frame[right] = celik_beyaz;
            led.write(brightness(frame.iter().cloned(), usb_safe(255))).unwrap();
            delay.delay_millis(40);
        }

        // 4. BİTİŞ: Tüm halkada yavaşça sönme
        for i in (0..255).rev().step_by(10) {
            for px in &mut frame {
                *px = ruzgar_mavi;
            }
            led.write(brightness(frame.iter().cloned(), usb_safe(i as u8))).unwrap();
            delay.delay_millis(15);
        }

        for px in &mut frame {
            *px = kapali;
        }
        led.write(frame.iter().cloned()).unwrap();
        delay.delay_millis(2000); // Yeniden dolma süresi (Cooldown)
    }
}