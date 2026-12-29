#!/usr/bin/env perl
# Lists archive files under a directory (or one file) by extension or by magic bytes.
# Used by scripts/secret_scan.sh (Phase 31): ZIP/JAR/AAR/APK (PK\x03\x04), TAR ("ustar" at 257),
# GZIP (\x1f\x8b), XZ (\xfd7zXZ\x00) and BZIP2 ("BZh") — whatever the file is called.
#   perl scripts/find_archives.pl <dir-or-file>
# One path per line. Exit 0 (also when nothing matches), 2 on usage errors.
use strict;
use warnings;
use File::Find ();

my $root = shift @ARGV;
if (!defined $root || !-e $root) {
    print STDERR "usage: find_archives.pl <dir-or-file>\n";
    exit 2;
}

my @out;
my $check = sub {
    my $p = shift;
    return if !-f $p;
    my $lc = lc $p;
    if ($lc =~ /\.(zip|jar|aar|apk|tar|tar\.gz|tgz|gz|tar\.xz|txz|xz|tar\.bz2|tbz2|bz2)$/) {
        push @out, $p;
        return;
    }
    open(my $fh, '<:raw', $p) or return;
    my $head = '';
    read($fh, $head, 512);
    close $fh;
    return if length($head) < 4;
    my $m = substr($head, 0, 8);
    if ($m =~ /^PK\x03\x04/ || $m =~ /^\x1f\x8b/ || $m =~ /^\xfd7zXZ\x00/ || $m =~ /^BZh/) {
        push @out, $p;
        return;
    }
    if (length($head) >= 262 && substr($head, 257, 5) eq 'ustar') {
        push @out, $p;
    }
};

if (-d $root) {
    File::Find::find({ no_chdir => 1, wanted => sub { $check->($_) } }, $root);
} else {
    $check->($root);
}
print "$_\n" for sort @out;
exit 0;
