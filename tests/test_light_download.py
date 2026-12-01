"""Exercise Oval's actual format selectors with yt-dlp, without downloading files."""
import re
import unittest
from pathlib import Path

from yt_dlp import YoutubeDL
from yt_dlp.utils import DownloadError, ExtractorError

source = (Path(__file__).resolve().parents[1] / 'src/downloads.rs').read_text(encoding='utf-8')
selector = re.search(r'args\[format\] = "(bv\*[^"\n]+)"', source).group(1)
sort = re.search(r'Some\(h\) if h == "light" => "([^"]+)"', source).group(1)
mp3_args = re.search(r'fn audio_args\(bitrate:.*?\n}', source, re.S).group(0)
mp3_selector = re.search(r'"-f",\s*"([^"]+)"', mp3_args).group(1)


def video(name, height, bitrate):
    return {'format_id': name, 'url': f'https://example.invalid/{name}.mp4',
            'ext': 'mp4', 'vcodec': 'avc1.64001f', 'acodec': 'none',
            'height': height, 'width': height * 16 // 9, 'tbr': bitrate, 'fps': 30}


def select(formats):
    formats = formats + [{'format_id': 'audio', 'url': 'https://example.invalid/audio.m4a',
                         'ext': 'm4a', 'vcodec': 'none', 'acodec': 'mp4a.40.2', 'abr': 96}]
    with YoutubeDL({'quiet': True, 'no_warnings': True, 'format': selector,
                    'format_sort': sort.split(',')}) as ydl:
        return ydl.process_ie_result({'id': 'fixture', 'title': 'Fixture', 'extractor': 'generic',
                                      'extractor_key': 'Generic', 'formats': formats}, download=False)


class LightDownloadTests(unittest.TestCase):
    def test_caps_resolution_and_prefers_lower_bitrate(self):
        result = select([video('fullhd', 1080, 4000), video('hd-large', 720, 2500),
                         video('hd-small', 720, 800), video('sd', 360, 400)])
        self.assertEqual(result['requested_formats'][0]['format_id'], 'hd-small')

    def test_uses_lower_resolution_when_720_is_unavailable(self):
        result = select([video('fullhd', 1080, 4000), video('sd', 480, 600)])
        self.assertEqual(result['requested_formats'][0]['height'], 480)

    def test_does_not_silently_download_an_oversized_resolution(self):
        with self.assertRaises((DownloadError, ExtractorError)):
            select([video('fullhd', 1080, 4000)])


class Mp3DownloadTests(unittest.TestCase):
    @staticmethod
    def audio(ext, codec, bitrate):
        return {'format_id': ext, 'url': f'https://example.invalid/audio.{ext}', 'ext': ext,
                'vcodec': 'none', 'acodec': codec, 'abr': bitrate}

    @staticmethod
    def select_audio(formats):
        with YoutubeDL({'quiet': True, 'no_warnings': True, 'format': mp3_selector}) as ydl:
            return ydl.process_ie_result(
                {'id': 'fixture', 'title': 'Fixture', 'extractor': 'generic',
                 'extractor_key': 'Generic', 'formats': formats}, download=False)

    def test_prefers_native_mp3_to_audio_that_needs_conversion(self):
        result = self.select_audio([self.audio('mp3', 'mp3', 128),
                                    self.audio('m4a', 'mp4a.40.2', 192)])
        self.assertEqual(result['format_id'], 'mp3')

    def test_selects_audio_only_when_combined_video_is_also_available(self):
        combined = dict(video('combined', 1080, 4000), acodec='mp4a.40.2')
        audio = self.audio('m4a', 'mp4a.40.2', 96)
        result = self.select_audio([combined, audio])
        self.assertEqual(result['format_id'], 'm4a')
        self.assertEqual(result['vcodec'], 'none')

    def test_falls_back_to_combined_video_if_it_is_the_only_source_of_audio(self):
        combined = dict(video('combined', 1080, 4000), acodec='mp4a.40.2')
        self.assertEqual(self.select_audio([combined])['format_id'], 'combined')

    def test_does_not_download_silent_video_as_a_fallback(self):
        with self.assertRaisesRegex((DownloadError, ExtractorError), 'Requested format is not available'):
            self.select_audio([video('silent', 1080, 4000)])


if __name__ == '__main__':
    unittest.main()
