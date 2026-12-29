#!/usr/bin/env perl
# Image metadata reader for scripts/secret_scan.sh (Phase 31).
# Reads PNG, JPEG, WebP, GIF and TIFF metadata without external libraries (core Perl only;
# Compress::Zlib is used to inflate PNG zTXt/iTXt text chunks).
#
# Usage:
#   perl scripts/scan_image_meta.pl --strings <image>   # extracted metadata text, one string per line
#   perl scripts/scan_image_meta.pl --flags <image>     # metadata categories present, one per line:
#                                                       #   text exif gps xmp comment iptc c2pa time
#   perl scripts/scan_image_meta.pl --list <image>      # human-readable dump (flags + strings)
# Exit code 0 on success (also for unsupported image types: prints nothing), 2 on I/O errors.
# Never prints anything for a clean PNG (IHDR/IDAT/IEND/sRGB/gAMA/pHYs/cHRM/bKGD/tRNS only).
use strict;
use warnings;
use Compress::Zlib ();

my $mode = shift @ARGV;
my $file = shift @ARGV;
if (!defined $mode || !defined $file || ($mode ne '--strings' && $mode ne '--flags' && $mode ne '--list')) {
    print STDERR "usage: scan_image_meta.pl --strings|--flags|--list <image>\n";
    exit 2;
}
open(my $fh, '<:raw', $file) or exit 2;
local $/;
my $data = <$fh>;
close $fh;
exit 0 if !defined $data || length($data) < 8;

my @strings;
my %flags;

sub add_string {
    my ($s) = @_;
    return if !defined $s;
    $s =~ s/\x00+/ /g;
    $s =~ s/[^\x09\x0a\x0d\x20-\x7e]//g;
    $s =~ s/^\s+|\s+$//g;
    $s =~ s/\s+/ /g;
    push @strings, $s if length($s) >= 4;
}

# Collect printable ASCII and UTF-16LE/BE runs from a metadata buffer.
sub collect {
    my ($buf) = @_;
    return if !defined $buf;
    while ($buf =~ /([\x20-\x7e\t\r\n]{4,})/g) { add_string($1); }
    while ($buf =~ /((?:[\x20-\x7e\t\r\n]\x00){4,})/g) { my $u = $1; $u =~ s/\x00//g; add_string($u); }
    while ($buf =~ /((?:\x00[\x20-\x7e\t\r\n]){4,})/g) { my $u = $1; $u =~ s/\x00//g; add_string($u); }
}

# TIFF/EXIF block: detect GPS IFD, collect ASCII strings. $tiff is the TIFF header payload.
sub tiff_parse {
    my ($buf) = @_;
    return if length($buf) < 8;
    my $bo = substr($buf, 0, 2);
    my $le = ($bo eq 'II') ? 1 : ($bo eq 'MM') ? 0 : -1;
    return if $le < 0;
    my $u16 = sub { my $p = shift; my @b = unpack('C2', substr($buf, $p, 2)); return $le ? ($b[0] | ($b[1] << 8)) : (($b[0] << 8) | $b[1]); };
    my $u32 = sub { my $p = shift; my @b = unpack('C4', substr($buf, $p, 4)); return $le ? ($b[0] | ($b[1] << 8) | ($b[2] << 16) | ($b[3] << 24)) : (($b[0] << 24) | ($b[1] << 16) | ($b[2] << 8) | $b[3]); };
    return if $u16->(2) != 42;
    my @ifds = ($u32->(4));
    my %seen;
    my $guard = 0;
    while (@ifds && $guard++ < 8) {
        my $off = shift @ifds;
        next if !defined $off || $off < 8 || $off + 2 > length($buf) || $seen{$off}++;
        my $n = $u16->($off);
        for (my $i = 0; $i < $n && $n < 512; $i++) {
            my $e = $off + 2 + $i * 12;
            last if $e + 12 > length($buf);
            my $tag = $u16->($e);
            my $cnt = $u32->($e + 4);
            if ($tag == 0x8825) { $flags{gps} = 1; }          # GPS IFD pointer
            if ($tag == 0x8769) { my $sub = $u32->($e + 8); push @ifds, $sub if $sub > 0; } # Exif IFD
            if (($tag == 0x9003 || $tag == 0x0132 || $tag == 0x010e || $tag == 0x010f || $tag == 0x0110 || $tag == 0x013b || $tag == 0x8298 || $tag == 0x9c9b || $tag == 0x9c9c || $tag == 0x9c9d) && $cnt >= 4 && $cnt < 4096) {
                my $voff = $u32->($e + 8);
                if ($voff > 0 && $voff + $cnt <= length($buf)) { collect(substr($buf, $voff, $cnt)); }
            }
        }
        my $next = $off + 2 + $n * 12;
        if ($next + 4 <= length($buf)) { my $no = $u32->($next); push @ifds, $no if $no > 0; }
    }
    collect($buf);
}

my $magic = substr($data, 0, 8);

# ---------------------------------------------------------------- PNG
if ($magic eq "\x89PNG\r\n\x1a\n") {
    my $p = 8;
    my $len = length($data);
    while ($p + 8 <= $len) {
        my ($clen, $type) = unpack('N a4', substr($data, $p, 8));
        last if $clen > $len || $p + 12 + $clen > $len;
        my $body = substr($data, $p + 8, $clen);
        $p += 12 + $clen;
        if ($type eq 'tEXt') {
            $flags{text} = 1;
            my ($k, $v) = split(/\x00/, $body, 2);
            add_string($k) if defined $k;
            add_string($v) if defined $v;
        } elsif ($type eq 'zTXt') {
            $flags{text} = 1;
            my ($k, $rest) = split(/\x00/, $body, 2);
            add_string($k) if defined $k;
            if (defined $rest && length($rest) > 1) {
                my $txt = eval { Compress::Zlib::uncompress(substr($rest, 1)) };
                if (defined $txt) { add_string($txt); } else { $flags{bad_zlib} = 1; }
            }
        } elsif ($type eq 'iTXt') {
            $flags{text} = 1;
            my $z = index($body, "\x00");
            my $k = $z >= 0 ? substr($body, 0, $z) : $body;
            my $rest = $z >= 0 ? substr($body, $z + 1) : '';
            my $comp = length($rest) >= 1 ? ord(substr($rest, 0, 1)) : 0;
            my $r2 = length($rest) >= 2 ? substr($rest, 2) : '';
            my $z2 = index($r2, "\x00");
            my $lang = $z2 >= 0 ? substr($r2, 0, $z2) : '';
            my $r3 = $z2 >= 0 ? substr($r2, $z2 + 1) : '';
            my $z3 = index($r3, "\x00");
            my $trans = $z3 >= 0 ? substr($r3, 0, $z3) : '';
            my $txt = $z3 >= 0 ? substr($r3, $z3 + 1) : '';
            add_string($k);
            add_string($lang);
            add_string($trans);
            if (length($txt)) {
                if ($comp == 1) {
                    my $raw = eval { Compress::Zlib::uncompress($txt) };
                    if (defined $raw) { add_string($raw); } else { $flags{bad_zlib} = 1; }
                } else { add_string($txt); }
            }
            $flags{xmp} = 1 if $k =~ /xmp/i;
        } elsif ($type eq 'eXIf') {
            $flags{exif} = 1;
            tiff_parse($body);
        } elsif ($type eq 'caBX' || $type eq 'jumb') {
            $flags{c2pa} = 1;
            collect($body);
        } elsif ($type eq 'tIME') {
            $flags{time} = 1;
        } elsif ($type eq 'IEND') {
            last;
        }
    }
}

# ---------------------------------------------------------------- JPEG
elsif (substr($data, 0, 2) eq "\xFF\xD8") {
    my $p = 2;
    my $len = length($data);
    while ($p + 4 <= $len) {
        $p++ while $p < $len && ord(substr($data, $p, 1)) == 0xFF && $p + 1 < $len && ord(substr($data, $p + 1, 1)) == 0xFF;
        last if $p + 2 > $len;
        last if ord(substr($data, $p, 1)) != 0xFF;
        my $m = ord(substr($data, $p + 1, 1));
        $p += 2;
        last if $m == 0xD9 || $m == 0xDA;
        next if $m == 0x01 || ($m >= 0xD0 && $m <= 0xD7);
        last if $p + 2 > $len;
        my $sl = unpack('n', substr($data, $p, 2));
        last if $sl < 2 || $p + $sl > $len;
        my $seg = substr($data, $p + 2, $sl - 2);
        $p += $sl;
        if ($m == 0xE1) { # APP1
            if (substr($seg, 0, 6) eq "Exif\x00\x00") {
                $flags{exif} = 1;
                tiff_parse(substr($seg, 6));
            } elsif ($seg =~ /http:\/\/ns\.adobe\.com\/xap/ || $seg =~ /<x:xmpmeta/) {
                $flags{xmp} = 1;
                collect($seg);
            } else {
                add_string($seg);
            }
        } elsif ($m == 0xEB) { # APP11 JUMBF / C2PA
            if ($seg =~ /jumb|c2pa|JUMBF/i) { $flags{c2pa} = 1; }
            collect($seg);
        } elsif ($m == 0xED) { # APP13 IPTC/Photoshop
            $flags{iptc} = 1;
            collect($seg);
        } elsif ($m == 0xFE) { # COM
            $flags{comment} = 1;
            collect($seg);
        } elsif ($m == 0xE0 || $m == 0xE2 || $m == 0xEE) {
            # JFIF/ICC/Adobe segments: no descriptive text expected; scan only for embedded text runs
            collect($seg) if $m != 0xE2;
        }
    }
}

# ---------------------------------------------------------------- WebP
elsif (substr($data, 0, 4) eq 'RIFF' && substr($data, 8, 4) eq 'WEBP') {
    my $p = 12;
    my $len = length($data);
    while ($p + 8 <= $len) {
        my ($cc, $clen) = unpack('a4 V', substr($data, $p, 8));
        last if $p + 8 + $clen > $len;
        my $body = substr($data, $p + 8, $clen);
        $p += 8 + $clen + ($clen & 1);
        if ($cc eq 'EXIF') { $flags{exif} = 1; tiff_parse($body =~ /^Exif\x00\x00/ ? substr($body, 6) : $body); }
        elsif ($cc eq 'XMP ') { $flags{xmp} = 1; collect($body); }
        elsif ($cc eq 'ICCP') { }
        elsif ($cc =~ /C2PA|c2pa|jumb/i) { $flags{c2pa} = 1; collect($body); }
    }
}

# ---------------------------------------------------------------- GIF
elsif ($magic =~ /^GIF8[79]a/) {
    my $p = 13;
    my $len = length($data);
    my $flags_byte = ord(substr($data, 10, 1));
    $p += 3 * (2 ** (($flags_byte & 7) + 1)) if $flags_byte & 0x80;
    my $guard = 0;
    while ($p < $len && $guard++ < 4096) {
        my $b = ord(substr($data, $p, 1));
        if ($b == 0x3B) { last; }
        if ($b == 0x21 && $p + 1 < $len) {
            my $label = ord(substr($data, $p + 1, 1));
            $p += 2;
            my $chunk = '';
            while ($p < $len) {
                my $sz = ord(substr($data, $p, 1)); $p++;
                last if $sz == 0;
                my $sub = substr($data, $p, $sz); $chunk .= $sub; $p += $sz;
                last if $p >= $len;
                my $n = ord(substr($data, $p, 1));
                # sub-block chain continues until 0
                if ($n == 0) { $p++; last; }
            }
            if ($label == 0xFE) { $flags{comment} = 1; collect($chunk); }
            elsif ($label == 0xFF) {
                if ($chunk =~ /XMP|C2PA|jumb/i) { $flags{xmp} = 1 if $chunk =~ /XMP/i; $flags{c2pa} = 1 if $chunk =~ /C2PA|jumb/i; }
                collect($chunk);
            } elsif ($label == 0x01) { $flags{text} = 1; collect($chunk); }
            next;
        }
        if ($b == 0x2C) {
            last if $p + 10 > $len;
            my $f = ord(substr($data, $p + 9, 1));
            $p += 10;
            $p += 3 * (2 ** (($f & 7) + 1)) if $f & 0x80;
            $p++; # LZW minimum code size
            while ($p < $len) { my $sz = ord(substr($data, $p, 1)); $p++; last if $sz == 0; $p += $sz; }
            next;
        }
        $p++;
    }
}

# ---------------------------------------------------------------- TIFF
elsif ($magic =~ /^(II\x2a\x00|MM\x00\x2a)/) {
    $flags{exif} = 1;
    tiff_parse($data);
}

my @flag_order = qw(text exif gps xmp comment iptc c2pa time bad_zlib);
my @present = grep { $flags{$_} } @flag_order;

if ($mode eq '--flags') {
    print "$_\n" for @present;
} elsif ($mode eq '--strings') {
    my %seen;
    for my $s (@strings) {
        next if $seen{$s}++;
        print "$s\n";
    }
} else {
    print "flags: ", (@present ? join(' ', @present) : '(none)'), "\n";
    my %seen;
    for my $s (@strings) {
        next if $seen{$s}++;
        my $t = length($s) > 160 ? substr($s, 0, 157) . '...' : $s;
        print "string: $t\n";
    }
}
exit 0;
