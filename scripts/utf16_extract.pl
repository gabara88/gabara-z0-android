#!/usr/bin/env perl
# UTF-16 text helper for scripts/secret_scan.sh (Phase 31).
#
#   perl scripts/utf16_extract.pl --strings <file-or-dir>
#       Prints text that is hidden from a plain byte grep:
#       - files that are UTF-16 text as a whole (BOM, or >= 30 % NUL bytes strictly on the
#         odd (LE) or even (BE) byte positions) are decoded completely;
#       - any UTF-16LE / UTF-16BE runs of >= 5 printable characters inside binary data
#         (executables, APKs, nested archives, image metadata) are extracted.
#       For a directory, each output line is prefixed with "relative/path<TAB>".
#       UTF-8 / ASCII text is not printed again (plain grep already covers it).
#   perl scripts/utf16_extract.pl --check <file>
#       Exit 0 and print "UTF-16LE" / "UTF-16BE" when the file is UTF-16 text as a whole.
# Exit code 0 on success, 2 on usage or I/O errors.
use strict;
use warnings;
use Encode qw(decode encode);

my $mode = shift @ARGV;
my $target = shift @ARGV;
if (!defined $mode || !defined $target || ($mode ne '--strings' && $mode ne '--check')) {
    print STDERR "usage: utf16_extract.pl --strings <file-or-dir> | --check <file>\n";
    exit 2;
}

sub slurp {
    my ($f, $cap) = @_;
    open(my $fh, '<:raw', $f) or return undef;
    my $buf = '';
    if (defined $cap) { read($fh, $buf, $cap); }
    else { local $/; $buf = <$fh>; }
    close $fh;
    return defined $buf ? $buf : '';
}

# Return 'LE' / 'BE' when the buffer looks like whole-file UTF-16 text, else ''.
sub utf16_kind {
    my ($buf) = @_;
    return '' if length($buf) < 4;
    if (substr($buf, 0, 2) eq "\xFF\xFE") { return 'LE'; }
    if (substr($buf, 0, 2) eq "\xFE\xFF") { return 'BE'; }
    my $n = length($buf) > 2048 ? 2048 : length($buf);
    my ($e0, $o0) = (0, 0);
    for (my $i = 0; $i < $n; $i++) {
        if (ord(substr($buf, $i, 1)) == 0) { if ($i % 2 == 0) { $e0++; } else { $o0++; } }
    }
    my $e = $e0 / $n; my $o = $o0 / $n;
    return 'LE' if $o >= 0.30 && $o <= 0.62 && $e <= 0.06;
    return 'BE' if $e >= 0.30 && $e <= 0.62 && $o <= 0.06;
    return '';
}

sub clean_utf8 {
    my ($s) = @_;
    my $out = '';
    for my $ch (split(//, $s)) {
        my $c = ord($ch);
        if ($c == 9 || $c == 10 || $c == 13 || ($c >= 32 && $c <= 126)) { $out .= $ch; }
        elsif ($c >= 160) { $out .= encode('UTF-8', $ch); }
        else { $out .= ' '; }
    }
    $out =~ s/[ \t]+/ /g;
    $out =~ s/^\s+|\s+$//g;
    return $out;
}

sub decode_whole {
    my ($buf, $kind) = @_;
    $buf = substr($buf, 2) if substr($buf, 0, 2) eq "\xFF\xFE" || substr($buf, 0, 2) eq "\xFE\xFF";
    $buf .= "\x00" if length($buf) % 2 == 1;
    my $enc = $kind eq 'LE' ? 'UTF-16LE' : 'UTF-16BE';
    my $txt = eval { decode($enc, $buf, Encode::FB_DEFAULT) };
    return '' if !defined $txt;
    $txt =~ s/\x00//g;
    return clean_utf8($txt);
}

sub utf16_runs {
    my ($buf) = @_;
    my $out = '';
    # UTF-16LE: printable ASCII char followed by NUL, >= 5 repeats
    while ($buf =~ /((?:[\x20-\x7e]\x00){5,})/g) {
        my $u = $1; $u =~ s/\x00//g; $out .= $u . "\n";
    }
    # UTF-16BE: NUL followed by printable ASCII char
    while ($buf =~ /((?:\x00[\x20-\x7e]){5,})/g) {
        my $u = $1; $u =~ s/\x00//g; $out .= $u . "\n";
    }
    return $out;
}

if ($mode eq '--check') {
    my $head = slurp($target, 4096);
    exit 2 if !defined $head;
    my $k = utf16_kind($head);
    if ($k ne '') { print "UTF-16$k\n"; exit 0; }
    exit 1;
}

my @files;
if (-d $target) {
    my @stack = ($target);
    my $guard = 0;
    while (@stack && $guard++ < 20000) {
        my $d = pop @stack;
        opendir(my $dh, $d) or next;
        for my $name (sort readdir($dh)) {
            next if $name eq '.' || $name eq '..' || $name eq '.git';
            my $p = "$d/$name";
            if (-d $p) { push @stack, $p; }
            elsif (-f $p) { push @files, $p; }
        }
        closedir($dh);
    }
    @files = sort @files;
} elsif (-f $target) {
    @files = ($target);
} else {
    exit 2;
}
my $dirprefix = (-d $target) ? $target : '';
$dirprefix =~ s{[\\/]+$}{};

for my $f (@files) {
    my $size = -s $f;
    next if !defined $size || $size < 8;
    next if $size > 80 * 1024 * 1024;
    my $buf = slurp($f);
    next if !defined $buf || length($buf) < 8;
    my $rel = $f;
    if ($dirprefix ne '') { $rel =~ s/^\Q$dirprefix\E[\\\/]?//; $rel =~ s{\\}{/}g; }
    if (-d $target) {
        my $k = utf16_kind(substr($buf, 0, 4096));
        if ($k ne '') {
            my $txt = decode_whole($buf, $k);
            for my $line (split(/\n/, $txt)) { print "$rel\t$line\n" if length($line) >= 3; }
        } else {
            my $runs = utf16_runs($buf);
            for my $line (split(/\n/, $runs)) { print "$rel\t$line\n" if length($line) >= 3; }
        }
    } else {
        my $k = utf16_kind(substr($buf, 0, 4096));
        if ($k ne '') { print decode_whole($buf, $k), "\n"; }
        else { my $runs = utf16_runs($buf); print $runs; }
    }
}
exit 0;
