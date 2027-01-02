// WaveOut is the only playback clock. Each buffer stays pinned until Windows
// confirms that the header has left its queue.
use super::*;
use std::collections::VecDeque;
use windows_sys::Win32::Media::{Audio::*, MMTIME, TIME_BYTES, TIME_MS, TIME_SAMPLES};
struct Buffer {
    hdr: Box<WAVEHDR>,
    data: Vec<u8>,
}
const SIZE: u32 = std::mem::size_of::<WAVEHDR>() as u32;
pub struct Sound {
    handle: HWAVEOUT,
    queue: VecDeque<Buffer>,
    played: usize,
    paused: bool,
}
impl Sound {
    pub fn open() -> Res<Self> {
        unsafe {
            let mut handle = null_mut();
            let format = WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_PCM as u16,
                nChannels: 2,
                nSamplesPerSec: 48000,
                nAvgBytesPerSec: 192000,
                nBlockAlign: 4,
                wBitsPerSample: 16,
                cbSize: 0,
            };
            let rc = waveOutOpen(&mut handle, WAVE_MAPPER, &format, 0, 0, 0);
            if rc != 0 {
                return Err(format!("Windows could not open an audio output ({rc}). Check the selected playback device."));
            }
            Ok(Self {
                handle,
                queue: VecDeque::new(),
                played: 0,
                paused: false,
            })
        }
    }
    pub fn pause(&mut self, yes: bool) {
        if yes != self.paused {
            unsafe {
                if yes {
                    waveOutPause(self.handle);
                } else {
                    waveOutRestart(self.handle);
                }
            }
            self.paused = yes
        }
    }
    pub fn room(&self) -> bool {
        self.queue.len() < 12
    }
    pub fn empty(&self) -> bool {
        self.queue.is_empty()
    }
    pub fn push(&mut self, mut data: Vec<u8>, len: usize) -> Res<()> {
        unsafe {
            let mut hdr: Box<WAVEHDR> = Box::new(zeroed());
            hdr.lpData = data.as_mut_ptr();
            hdr.dwBufferLength = (len * 192) as u32;
            if waveOutPrepareHeader(self.handle, hdr.as_mut(), SIZE) != 0 {
                return Err("Cannot queue audio on this device.".into());
            }
            if waveOutWrite(self.handle, hdr.as_mut(), SIZE) != 0 {
                waveOutUnprepareHeader(self.handle, hdr.as_mut(), SIZE);
                return Err("Audio output failed.".into());
            }
            self.queue.push_back(Buffer { hdr, data });
            Ok(())
        }
    }
    pub fn position(&mut self, pipe: &media::Pipe) -> usize {
        unsafe {
            while let Some(item) = self.queue.front_mut() {
                if std::ptr::addr_of!(item.hdr.dwFlags).read_volatile() & WHDR_DONE == 0 {
                    break;
                }
                if waveOutUnprepareHeader(self.handle, item.hdr.as_mut(), SIZE) != 0 {
                    break;
                }
                let b = self.queue.pop_front().unwrap();
                self.played += b.hdr.dwBufferLength as usize / 192;
                pipe.give(b.data);
            }
            let mut t: MMTIME = zeroed();
            t.wType = TIME_SAMPLES;
            let mut pos = self.played;
            if waveOutGetPosition(self.handle, &mut t, std::mem::size_of::<MMTIME>() as u32) == 0 {
                let v = match t.wType {
                    TIME_MS => t.u.ms,
                    TIME_BYTES => t.u.cb / 192,
                    TIME_SAMPLES => t.u.sample / 48,
                    _ => 0,
                };
                pos = pos.max(v as usize)
            }
            pos
        }
    }
}
impl Drop for Sound {
    fn drop(&mut self) {
        unsafe {
            waveOutReset(self.handle);
            while let Some(mut b) = self.queue.pop_front() {
                if waveOutUnprepareHeader(self.handle, b.hdr.as_mut(), SIZE) != 0 {
                    std::mem::forget(b)
                }
            }
            waveOutClose(self.handle);
        }
    }
}
